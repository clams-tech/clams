#![doc = "LND sync streams and per-stream statistics."]

use crate::connections::lightning_records::{count_checkpoint, streams_with_rows};
use clams_storage_sqlite::LndCheckpoint;
use std::collections::BTreeSet;

#[doc = "One LND stream that wrote records into the archive."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum LndStream {
    #[doc = "Invoices."]
    Invoices,
    #[doc = "Payments."]
    Payments,
    #[doc = "Forwarding events."]
    Forwards,
    #[doc = "Confirmed wallet transactions."]
    Transactions,
    #[doc = "Channel snapshots."]
    Channels,
}

impl LndStream {
    #[doc = "Stable name used in CLI output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwards",
            Self::Transactions => "transactions",
            Self::Channels => "channels",
        }
    }
}

#[doc = "What one LND sync committed into the archive."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LndSyncStats {
    #[doc = "Checkpoints committed by this sync."]
    pub checkpoints: u32,
    #[doc = "Record rows that changed across all checkpoints; rows already stored with the same values and cursors are not counted."]
    pub records: u64,
    #[doc = "Streams that wrote at least one record."]
    pub streams: BTreeSet<LndStream>,
}

impl LndSyncStats {
    pub(super) fn record(&mut self, checkpoint: &LndCheckpoint, records: usize) {
        count_checkpoint(&mut self.checkpoints, &mut self.records, records);
        let counts = [
            (LndStream::Invoices, checkpoint.invoices.len()),
            (LndStream::Payments, checkpoint.payments.len()),
            (LndStream::Forwards, checkpoint.forwards.len()),
            (
                LndStream::Transactions,
                checkpoint
                    .chain
                    .connection_transactions
                    .len()
                    .saturating_add(checkpoint.chain.removed_transactions.len()),
            ),
            (
                LndStream::Channels,
                checkpoint
                    .channels
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.channels.len()),
            ),
        ];
        self.streams.extend(streams_with_rows(counts));
    }
}
