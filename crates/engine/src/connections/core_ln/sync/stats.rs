#![doc = "Core Lightning sync streams and per-stream statistics."]

use crate::connections::lightning_records::{count_checkpoint, streams_with_rows};
use clams_storage_sqlite::ClnCheckpoint;
use std::collections::BTreeSet;

#[doc = "One Core Lightning stream that wrote records into the archive."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CoreLnStream {
    #[doc = "Invoices."]
    Invoices,
    #[doc = "Outgoing payment parts."]
    Payments,
    #[doc = "Settled forwards."]
    Forwards,
    #[doc = "Channel movements."]
    ChannelMoves,
    #[doc = "Chain movements."]
    ChainMoves,
    #[doc = "Confirmed wallet transactions."]
    Transactions,
    #[doc = "Wallet outputs."]
    WalletOutputs,
    #[doc = "Open and closed channel snapshots."]
    Channels,
}

impl CoreLnStream {
    #[doc = "Stable name used in CLI output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwards",
            Self::ChannelMoves => "channel_moves",
            Self::ChainMoves => "chain_moves",
            Self::Transactions => "transactions",
            Self::WalletOutputs => "wallet_outputs",
            Self::Channels => "channels",
        }
    }
}

#[doc = "What one Core Lightning sync committed into the archive."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CoreLnSyncStats {
    #[doc = "Checkpoints committed by this sync."]
    pub checkpoints: u32,
    #[doc = "Record rows that changed across all checkpoints; rows already stored with the same values and cursors are not counted."]
    pub records: u64,
    #[doc = "Streams that wrote at least one record."]
    pub streams: BTreeSet<CoreLnStream>,
}

impl CoreLnSyncStats {
    pub(super) fn record(&mut self, checkpoint: &ClnCheckpoint, records: usize) {
        count_checkpoint(&mut self.checkpoints, &mut self.records, records);
        let counts = [
            (CoreLnStream::Invoices, checkpoint.invoices.len()),
            (CoreLnStream::Payments, checkpoint.payments.len()),
            (CoreLnStream::Forwards, checkpoint.forwards.len()),
            (CoreLnStream::ChannelMoves, checkpoint.channel_moves.len()),
            (CoreLnStream::ChainMoves, checkpoint.chain_moves.len()),
            (
                CoreLnStream::Transactions,
                checkpoint.chain.connection_transactions.len(),
            ),
            (
                CoreLnStream::WalletOutputs,
                checkpoint.wallet_outputs.as_ref().map_or(0, Vec::len),
            ),
            (
                CoreLnStream::Channels,
                checkpoint
                    .channels
                    .iter()
                    .map(|snapshot| snapshot.channels.len())
                    .sum(),
            ),
        ];
        self.streams.extend(streams_with_rows(counts));
    }
}
