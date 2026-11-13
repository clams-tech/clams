#![doc = "Routing classification of a transaction as ordinary, channel or funding."]
use crate::bitcoin::output_at;
use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{OutPoint, Txid};
use clams_source::{SourceProtocol, closing::NativeCloseType, routing::NativeChannelRecord};

use super::{
    ChannelIndexCoverage, MissingChannelEvidence, RoutingInputs, TransactionProcessingLimits,
    TransactionRequest, TransactionReview,
};

pub(super) fn classify(
    request: &TransactionRequest<'_>,
    inputs: &RoutingInputs,
    limits: TransactionProcessingLimits,
    reviews: &mut Vec<TransactionReview>,
) {
    super::validation::validate_group(request, reviews);
    super::validation::validate_aliases(request, inputs, limits, reviews);
    if matches!(
        request.channel_index,
        ChannelIndexCoverage::Incomplete { .. }
    ) {
        reviews.push(TransactionReview::IncompleteChannelIndex);
    }
    let spent = request
        .observations
        .iter()
        .flat_map(|observation| {
            observation
                .transaction()
                .input
                .iter()
                .map(|input| input.previous_output)
        })
        .collect::<BTreeSet<_>>();
    let spent_transactions = spent
        .iter()
        .map(|outpoint| outpoint.txid)
        .collect::<BTreeSet<_>>();
    let mut channels = BTreeMap::<OutPoint, ChannelSummary>::new();
    for channel in &inputs.channels {
        if channel.network != request.scope.network() {
            reviews.push(TransactionReview::ScopeMismatch);
        }
        super::validation::check_source(request, &channel.observed, reviews);
        let Ok(record) = &channel.decoded else {
            reviews.push(TransactionReview::MalformedNative(channel.observed.clone()));
            continue;
        };
        let outpoint = record.funding_outpoint();
        if channels.entry(outpoint).or_default().merge(record) {
            reviews.push(TransactionReview::ConflictingChannelRecords(outpoint));
        }
        classify_channel(
            request,
            record,
            outpoint,
            record.capacity_sat(),
            &spent,
            reviews,
        );
        for extra in record.additional_funding_outpoints() {
            classify_channel(request, record, *extra, None, &spent, reviews);
        }
        classify_descendant(request.txid, record, &spent, &spent_transactions, reviews);
    }
}

fn classify_channel(
    request: &TransactionRequest<'_>,
    record: &NativeChannelRecord,
    outpoint: OutPoint,
    capacity: Option<u64>,
    spent: &BTreeSet<OutPoint>,
    reviews: &mut Vec<TransactionReview>,
) {
    let spends = spent.contains(&outpoint);
    if outpoint.txid == request.txid {
        classify_funding(request, record, outpoint, capacity, reviews);
    }
    let primary = outpoint == record.funding_outpoint();
    if primary
        && (record.closing_txid() == Some(request.txid)
            || record.last_commitment_txid() == Some(request.txid))
        && !spends
    {
        reviews.push(TransactionReview::ClosingAnchorWithoutFundingSpend(
            outpoint,
        ));
    }
    if spends {
        classify_spend(request, record, outpoint, primary, reviews);
    }
}

#[doc = r" Records the evidence missing for a channel funding output this transaction creates."]
fn classify_funding(
    request: &TransactionRequest<'_>,
    record: &NativeChannelRecord,
    outpoint: OutPoint,
    capacity: Option<u64>,
    reviews: &mut Vec<TransactionReview>,
) {
    let output = request
        .observations
        .first()
        .and_then(|observation| output_at(observation.transaction(), outpoint.vout));
    if output.is_none_or(|output| capacity.is_some_and(|value| value != output.value.to_sat())) {
        reviews.push(TransactionReview::FundingOutputMismatch(outpoint));
    }
    for missing in [
        MissingChannelEvidence::FundingKeys,
        MissingChannelEvidence::EstablishmentTerms,
    ] {
        reviews.push(TransactionReview::MissingChannelEvidence {
            funding_outpoint: outpoint,
            missing,
        });
    }
    if record.protocol() == SourceProtocol::Lnd {
        reviews.push(TransactionReview::MissingChannelEvidence {
            funding_outpoint: outpoint,
            missing: MissingChannelEvidence::ExactOpeningPush,
        });
    }
}

#[doc = r" Records the evidence missing for a close spending the funding outpoint."]
fn classify_spend(
    request: &TransactionRequest<'_>,
    record: &NativeChannelRecord,
    outpoint: OutPoint,
    primary: bool,
    reviews: &mut Vec<TransactionReview>,
) {
    let closes_here = primary && record.closing_txid() == Some(request.txid);
    if !closes_here && primary && record.closing_txid().is_some() {
        reviews.push(TransactionReview::ConflictingChannelRecords(outpoint));
    }
    let missing = if closes_here && record.close_type() == Some(NativeCloseType::Cooperative) {
        &[
            MissingChannelEvidence::FundingKeys,
            MissingChannelEvidence::FinalChannelState,
            MissingChannelEvidence::ClosingNegotiation,
        ][..]
    } else {
        &[MissingChannelEvidence::SupportedCloseInterpretation][..]
    };
    for missing in missing {
        reviews.push(TransactionReview::MissingChannelEvidence {
            funding_outpoint: outpoint,
            missing: *missing,
        });
    }
}

#[derive(Default)]
struct ChannelSummary {
    capacities: BTreeSet<u64>,
    closing: BTreeSet<Txid>,
    close_type: Option<CloseFamily>,
}

impl ChannelSummary {
    fn merge(&mut self, record: &NativeChannelRecord) -> bool {
        self.capacities.extend(record.capacity_sat());
        self.closing.extend(record.closing_txid());
        let mut conflict = false;
        if let Some(close_type) = record.close_type() {
            let family = CloseFamily::from(close_type);
            conflict = self.close_type.is_some_and(|prior| prior != family);
            self.close_type = Some(family);
        }
        conflict || self.capacities.len() > 1 || self.closing.len() > 1
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CloseFamily {
    Cooperative,
    Force,
    Breach,
    Canceled,
    Abandoned,
}

impl From<NativeCloseType> for CloseFamily {
    fn from(value: NativeCloseType) -> Self {
        match value {
            NativeCloseType::Cooperative => Self::Cooperative,
            NativeCloseType::LocalForce | NativeCloseType::RemoteForce => Self::Force,
            NativeCloseType::Breach => Self::Breach,
            NativeCloseType::FundingCanceled => Self::Canceled,
            NativeCloseType::Abandoned => Self::Abandoned,
        }
    }
}

fn classify_descendant(
    txid: Txid,
    record: &NativeChannelRecord,
    spent: &BTreeSet<OutPoint>,
    spent_transactions: &BTreeSet<Txid>,
    reviews: &mut Vec<TransactionReview>,
) {
    let known_ancestor = record
        .closing_txid()
        .into_iter()
        .chain(record.last_commitment_txid())
        .chain(record.commitment_txids().iter().copied())
        .any(|ancestor| spent_transactions.contains(&ancestor));
    let resolution = record.resolutions().iter().any(|resolution| {
        resolution.sweep_txid() == Some(txid) || spent.contains(&resolution.outpoint())
    });
    let known_candidate = record.commitment_txids().contains(&txid);
    if known_ancestor || resolution || known_candidate {
        let funding_outpoint = record.funding_outpoint();
        reviews.push(TransactionReview::MissingChannelEvidence {
            funding_outpoint,
            missing: MissingChannelEvidence::SupportedDescendantInterpretation,
        });
    }
}
