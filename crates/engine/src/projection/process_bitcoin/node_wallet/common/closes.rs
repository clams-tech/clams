#![doc = "How a wallet transaction relates to a retained LND closed channel."]

use bitcoin::{OutPoint, Txid};
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord};
use clams_source::closing::NativeCloseType;
use clams_source::routing::{
    NativeChannelRecord, NativeResolutionOutcome, decode_lnd_closed_channel_record,
};
use clams_source::transactions::NativeTransactionRecord;

use crate::projection::process_bitcoin::EvidenceGroup;

use super::super::super::LndSource;
use super::support::{ChannelRow, channel_row};

#[doc = r" How a wallet transaction relates to a retained LND closed channel."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::projection::process_bitcoin::node_wallet) enum ChannelClosePurpose {
    #[doc = r" The transaction is the row's reported closing transaction."]
    Close,
    #[doc = r" The transaction resolves a closing output or a first-stage HTLC output."]
    Sweep,
}

impl ChannelClosePurpose {
    #[doc = r" Stable purpose label shared with node-wallet wallet purposes."]
    pub(in crate::projection::process_bitcoin::node_wallet) const fn label(self) -> &'static str {
        match self {
            Self::Close => "channel_close",
            Self::Sweep => "channel_sweep",
        }
    }
}

#[doc = r" The first retained closed-channel row that gives a transaction a close purpose."]
pub(in crate::projection::process_bitcoin::node_wallet) struct ChannelCloseMatch {
    pub purpose: ChannelClosePurpose,
    pub source: ArchiveEvidence,
}

#[doc = r" Finds the retained LND closed-channel row, if any, that names `transaction`"]
#[doc = r" as its closing transaction or one of its sweeps."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a reason when a retained closed-channel row from this node does not"]
#[doc = r" decode or names a different funding outpoint than its identity."]
pub(in crate::projection::process_bitcoin::node_wallet) fn channel_close_purpose(
    group: &EvidenceGroup,
    lnd: &LndSource,
    transaction: &NativeTransactionRecord,
) -> Result<Option<ChannelCloseMatch>, String> {
    for record in &group.records {
        let BitcoinArchiveRecord::Support(support) = record else {
            continue;
        };
        if support.evidence.source != lnd.provider_source {
            continue;
        }
        let Some((ChannelRow::Closed, outpoint)) = channel_row(support)? else {
            continue;
        };
        let channel =
            decode_lnd_closed_channel_record(&support.payload, lnd.limits.native.max_payload_bytes)
                .map_err(|error| format!("retained LND closed-channel row is invalid: {error}"))?;
        if channel.funding_outpoint() != outpoint {
            return Err(
                "LND closed-channel identity differs from its decoded funding outpoint".into(),
            );
        }
        if let Some(purpose) = purpose(&channel, transaction) {
            return Ok(Some(ChannelCloseMatch {
                purpose,
                source: support.evidence.clone(),
            }));
        }
    }
    Ok(None)
}

fn purpose(
    channel: &NativeChannelRecord,
    transaction: &NativeTransactionRecord,
) -> Option<ChannelClosePurpose> {
    let txid = transaction.transaction().compute_txid();
    if channel.closing_txid() == Some(txid) {
        return Some(ChannelClosePurpose::Close);
    }
    let spends = |outpoint: OutPoint| {
        transaction
            .transaction()
            .input
            .iter()
            .any(|input| input.previous_output == outpoint)
    };
    let spends_unresolved = |parent: Txid| {
        transaction
            .transaction()
            .input
            .iter()
            .enumerate()
            .any(|(index, input)| {
                input.previous_output.txid == parent
                    && transaction
                        .previous_outpoints()
                        .get(index)
                        .and_then(|previous| previous.is_our_output())
                        != Some(true)
            })
    };
    let sweep = (channel.close_type() != Some(NativeCloseType::Cooperative)
        && channel.closing_txid().is_some_and(spends_unresolved))
        || channel.resolutions().iter().any(|resolution| {
            resolution.sweep_txid() == Some(txid)
                || spends(resolution.outpoint())
                || (resolution.outcome() == NativeResolutionOutcome::FirstStage
                    && resolution.sweep_txid().is_some_and(spends_unresolved))
        });
    sweep.then_some(ChannelClosePurpose::Sweep)
}
