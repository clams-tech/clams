#![doc = r" The owned nodes that report each channel a transaction funds, so a channel between two owned nodes is booked once, by its funder, with the peer's side owned."]

use std::collections::BTreeMap;

use bitcoin::{OutPoint, Txid};
use clams_bitcoin::archive::{ArchiveChannelKind, BitcoinArchiveRecord};
use clams_ledger::ConnectionId;
use clams_source::routing::{ChannelRecordKind, decode_channel_record};
use clams_storage_sqlite::api::ConnectionKind;

use crate::{
    projection::bitcoin::BitcoinArchiveOptions, projection::process_bitcoin::EvidenceGroup,
};

use super::super::Source;
use super::common::{channel_row, channel_supports, configured_lnd};

#[doc = r" The owned nodes reporting each channel funded by one transaction, by funding outpoint."]
#[derive(Default)]
pub(super) struct ChannelNodes {
    nodes: BTreeMap<OutPoint, Vec<ConnectionId>>,
}

impl ChannelNodes {
    #[doc = r" Reads the channel rows every LND and Core Lightning node in `sources` retains in"]
    #[doc = r" the group of transaction `txid`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a retained channel row whose identity or terms do not decode."]
    pub(super) fn collect(
        group: &EvidenceGroup,
        txid: Txid,
        sources: &[Source],
        options: &BitcoinArchiveOptions,
    ) -> Result<Self, String> {
        let mut found = Self::default();
        for source in sources {
            if let Some(lnd) = configured_lnd(source) {
                for support in channel_supports(group, lnd, txid)? {
                    if let Some((_, outpoint)) = channel_row(support)? {
                        found.add(outpoint, source.connection_id);
                    }
                }
            } else if source.kind == ConnectionKind::CoreLn {
                for outpoint in core_ln_channels(group, source, options)? {
                    if outpoint.txid == txid {
                        found.add(outpoint, source.connection_id);
                    }
                }
            }
        }
        Ok(found)
    }

    fn add(&mut self, outpoint: OutPoint, node: ConnectionId) {
        let nodes = self.nodes.entry(outpoint).or_default();
        if !nodes.contains(&node) {
            nodes.push(node);
        }
    }

    #[doc = r" The one other owned node reporting the channel at `outpoint`, the channel's"]
    #[doc = r" peer when `node` reports it too."]
    pub(super) fn peer(&self, outpoint: OutPoint, node: ConnectionId) -> Option<ConnectionId> {
        match self.nodes.get(&outpoint).map(Vec::as_slice) {
            Some([first, second]) if *first == node => Some(*second),
            Some([first, second]) if *second == node => Some(*first),
            Some(_) | None => None,
        }
    }
}

#[doc = r" The funding outpoints of the channel rows the Core Lightning node `source` retains."]
fn core_ln_channels(
    group: &EvidenceGroup,
    source: &Source,
    options: &BitcoinArchiveOptions,
) -> Result<Vec<OutPoint>, String> {
    let native = crate::connections::core_ln::native_wallet_source(source.connection_id);
    let max_bytes = options.preparation.processing.max_native_record_bytes;
    let mut outpoints = Vec::new();
    for record in &group.records {
        let BitcoinArchiveRecord::Channel(input) = record else {
            continue;
        };
        if input.evidence.source != native {
            continue;
        }
        let kind = match input.kind {
            ArchiveChannelKind::ClnPeerChannel => ChannelRecordKind::ClnPeerChannel,
            ArchiveChannelKind::ClnClosedChannel => ChannelRecordKind::ClnClosedChannel,
            ArchiveChannelKind::LndOpenChannel | ArchiveChannelKind::LndClosedChannel => {
                return Err("CoreLn source retains an LND channel record".into());
            }
        };
        let decoded = decode_channel_record(&input.payload, kind, max_bytes)
            .map_err(|error| format!("CoreLn channel record is invalid: {error}"))?;
        outpoints.push(decoded.funding_outpoint());
    }
    Ok(outpoints)
}
