#![doc = "Selects channel candidates for a node-wallet opening."]

use std::collections::BTreeMap;

use bitcoin::{OutPoint, Txid};
use clams_bitcoin::archive::SupportInput;
use clams_core::{
    StandardRuleConnections, build_standard_rules, node_wallet_funding::NodeReportedConfirmation,
};
use clams_ledger::{ConnectionId, DateTime, Utc};
use clams_source::funding::{NativeFundingPush, NativeFundingRecord};

use crate::{
    ProjectionError,
    projection::process_bitcoin::EvidenceGroup,
    projection::{bitcoin::BitcoinArchiveOptions, process_bitcoin::Source},
};

use super::super::{
    super::LndSource,
    NodeWalletOutcome,
    common::{channel_supports, decode_channel, review_outcome},
};

pub(super) struct ChannelCandidate<'a> {
    pub(super) support: &'a SupportInput,
    pub(super) record: NativeFundingRecord,
}

pub(super) enum ChannelSelection<'a> {
    NotCandidate,
    Review(NodeWalletOutcome),
    Selected(BTreeMap<OutPoint, ChannelCandidate<'a>>),
}

pub(super) fn select_channel_candidates<'a>(
    group: &'a EvidenceGroup,
    lnd: &LndSource,
    txid: Txid,
) -> Result<ChannelSelection<'a>, ProjectionError> {
    let mut candidates = BTreeMap::<OutPoint, ChannelCandidate<'a>>::new();
    let supports = match channel_supports(group, lnd, txid) {
        Ok(supports) => supports,
        Err(reason) => {
            let outcome = review_outcome(
                "funding",
                "invalid_channel_record",
                serde_json::json!({"reason": reason}),
            )?;
            return Ok(ChannelSelection::Review(outcome));
        }
    };
    for support in supports {
        let record = match decode_channel(support, lnd) {
            Ok(record) => record,
            Err(reason) => {
                let outcome = review_outcome(
                    "funding",
                    "invalid_channel_record",
                    serde_json::json!({"source": support.evidence, "reason": reason}),
                )?;
                return Ok(ChannelSelection::Review(outcome));
            }
        };
        let outpoint = record.outpoint();
        if outpoint.txid != txid {
            continue;
        }
        if let Some(previous) = candidates.get(&outpoint) {
            if previous.support.payload != support.payload {
                let outcome = review_outcome(
                    "funding",
                    "conflicting_channel_rows",
                    serde_json::json!({"outpoint": outpoint, "first": previous.support.evidence, "second": support.evidence}),
                )?;
                return Ok(ChannelSelection::Review(outcome));
            }
            continue;
        }
        candidates.insert(outpoint, ChannelCandidate { support, record });
    }
    if candidates.is_empty() {
        Ok(ChannelSelection::NotCandidate)
    } else {
        Ok(ChannelSelection::Selected(candidates))
    }
}

#[doc = r" Whether a peer opening reports no push this node received."]
pub(super) const fn remote_zero_push(record: &NativeFundingRecord) -> bool {
    matches!(record.push(), Some(NativeFundingPush::TruncatedSat(0)))
}

pub(in crate::projection::process_bitcoin::node_wallet) fn node_confirmation(
    record: &clams_source::transactions::NativeTransactionRecord,
    node_connection: ConnectionId,
) -> Result<Option<NodeReportedConfirmation>, ProjectionError> {
    let observed = record.observed();
    let (Some(confirmations), Some(height), Some(block_hash), Some(timestamp)) = (
        observed.confirmations,
        observed.block_height,
        observed.block_hash,
        observed.timestamp_seconds,
    ) else {
        return Ok(None);
    };
    let confirmation_count = u32::try_from(confirmations).map_err(
        ProjectionError::invalid_because("LND confirmation count exceeds u32"),
    )?;
    let block_height = u32::try_from(height).map_err(ProjectionError::invalid_because(
        "LND confirmation block height exceeds u32",
    ))?;
    let Some(transaction_timestamp) = DateTime::<Utc>::from_timestamp(timestamp, 0) else {
        return Ok(None);
    };
    Ok(Some(NodeReportedConfirmation {
        source_connection: node_connection,
        confirmation_count,
        block_height,
        block_hash: Some(block_hash),
        transaction_timestamp,
    }))
}

#[doc = r" The account rules of the node `source`'s lifecycle `plans`: its own connection and"]
#[doc = r" every owned peer node a plan posts to, such as the peer receiving an owned push."]
pub(in crate::projection::process_bitcoin::node_wallet) fn funding_rules(
    source: &Source,
    plans: &[clams_journal::JournalPlan],
    options: &BitcoinArchiveOptions,
) -> Result<clams_journal::rules::AccountRules, ProjectionError> {
    let nodes = plans
        .iter()
        .flat_map(clams_journal::JournalPlan::postings)
        .map(clams_journal::PostingIntent::connection_id)
        .chain([source.connection_id])
        .collect::<std::collections::BTreeSet<_>>();
    let on_chain = source
        .scope
        .sources
        .iter()
        .map(|binding| binding.wallet)
        .chain(nodes.iter().copied())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let nodes = nodes.into_iter().collect::<Vec<_>>();
    let known = on_chain.iter().chain(&nodes).copied().collect::<Vec<_>>();
    build_standard_rules(
        &options.chart,
        StandardRuleConnections {
            on_chain: &on_chain,
            lightning: &nodes,
            channel_claims: &nodes,
        },
        options.user_rules.for_wallets(&known),
    )
    .map_err(ProjectionError::from)
}
