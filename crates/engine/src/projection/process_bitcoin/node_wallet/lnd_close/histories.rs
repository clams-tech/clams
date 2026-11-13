#![doc = r" The archived history of each closed LND channel, read before processing: the facts its running balance sums."]

use std::collections::BTreeMap;

use bitcoin::OutPoint;
use clams_core::node_wallet_lnd::LndChannelHistory;
use clams_ledger::ConnectionId;

use crate::{Engine, ProjectionError};

use super::super::super::Source;

#[doc = r" Each closed channel's history, by connection and funding outpoint."]
#[derive(Default)]
pub(in crate::projection::process_bitcoin) struct Histories {
    by_channel: BTreeMap<(ConnectionId, OutPoint), LndChannelHistory>,
}

impl Histories {
    #[doc = r" Reads the history of every closed channel whose row names its short channel id."]
    pub(super) fn load(engine: &Engine, sources: &[Source]) -> Result<Self, ProjectionError> {
        let mut histories = Self::default();
        for source in sources.iter().filter(|source| source.lnd.is_some()) {
            let connection = source.connection_id;
            let closed = engine
                .store
                .lnd_closed_channel_flows(connection)
                .map_err(ProjectionError::SourceStorage)?;
            histories.by_channel.extend(closed.into_iter().map(|flows| {
                (
                    (connection, flows.funding),
                    LndChannelHistory {
                        push_sat: flows.push_sat,
                        received_msat: flows.received_msat,
                        paid_msat: flows.paid_msat,
                        forwarded_in_msat: flows.forwarded_in_msat,
                        forwarded_out_msat: flows.forwarded_out_msat,
                    },
                )
            }));
        }
        Ok(histories)
    }

    #[doc = r" The history of the channel `connection` funded at `funding`, when the archive has it."]
    pub(super) fn of(
        &self,
        connection: ConnectionId,
        funding: OutPoint,
    ) -> Option<LndChannelHistory> {
        self.by_channel.get(&(connection, funding)).copied()
    }
}
