#![doc = "How a wallet transaction relates to a retained LND closed channel."]

use bitcoin::{OutPoint, Transaction, Txid};
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord};
use clams_source::routing::{NativeChannelRecord, decode_lnd_closed_channel_record};

use crate::projection::process_bitcoin::EvidenceGroup;

use super::super::super::LndSource;
use super::support::{ChannelRow, channel_row};

#[doc = r" How a wallet transaction relates to a retained LND closed channel."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::projection::process_bitcoin::node_wallet) enum ChannelClosePurpose {
    #[doc = r" The transaction is the row's reported closing transaction."]
    Close,
    #[doc = r" The transaction is a reported resolution sweep, or spends an output of"]
    #[doc = r" the closing transaction, a resolution outpoint, or a reported sweep."]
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
    transaction: &Transaction,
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
    transaction: &Transaction,
) -> Option<ChannelClosePurpose> {
    let txid = transaction.compute_txid();
    if channel.closing_txid() == Some(txid) {
        return Some(ChannelClosePurpose::Close);
    }
    let spends = |outpoint: OutPoint| {
        transaction
            .input
            .iter()
            .any(|input| input.previous_output == outpoint)
    };
    let spends_from = |parent: Txid| {
        transaction
            .input
            .iter()
            .any(|input| input.previous_output.txid == parent)
    };
    let sweep = channel.closing_txid().is_some_and(spends_from)
        || channel.resolutions().iter().any(|resolution| {
            resolution.sweep_txid() == Some(txid)
                || spends(resolution.outpoint())
                || resolution.sweep_txid().is_some_and(spends_from)
        });
    sweep.then_some(ChannelClosePurpose::Sweep)
}
