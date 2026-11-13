#![doc = r" Exact borrowed forwarding and transaction page models."]

use super::PaymentRecord;
use crate::lnd_rest::ForwardPageCursor;
use bitcoin::Txid;
use std::fmt;

#[doc = r" A structurally checked page in LND's forwarding-history nanosecond series."]
#[derive(Clone, PartialEq, Eq)]
pub struct ForwardPage<'a> {
    pub(in crate::lnd_grpc) rows: Vec<ForwardRecord<'a>>,
    pub(in crate::lnd_grpc) next_cursor: ForwardPageCursor,
}

impl<'a> ForwardPage<'a> {
    #[doc = r" Exact nested forwarding event slices in strictly increasing"]
    #[doc = r" timestamp order."]
    #[must_use]
    pub fn rows(&self) -> &[ForwardRecord<'a>] {
        &self.rows
    }

    #[doc = r" Locally derived resume cursor for the next request in the same fixed"]
    #[doc = r" inclusive run boundary."]
    #[must_use]
    pub const fn next_cursor(&self) -> ForwardPageCursor {
        self.next_cursor
    }

    #[doc = r" Whether this empty response seals the current forwarding enumeration."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[doc = r" One exact nested forwarding event message and its source-native identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct ForwardRecord<'a> {
    pub(in crate::lnd_grpc) original: &'a [u8],
    pub(in crate::lnd_grpc) timestamp_ns: u64,
}

impl<'a> ForwardRecord<'a> {
    #[doc = r" Borrows the exact nested message bytes, preserving unknown fields."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Positive native LND forwarding-log key in Unix nanoseconds."]
    #[must_use]
    pub const fn timestamp_ns(&self) -> u64 {
        self.timestamp_ns
    }
}

#[doc = r" A structurally checked page in LND's indexed or legacy transaction domain."]
#[derive(Clone, PartialEq, Eq)]
pub struct TransactionPage<'a> {
    pub(in crate::lnd_grpc) indexes: Option<(u64, u64)>,
    pub(in crate::lnd_grpc) rows: Vec<TransactionRecord<'a>>,
}

impl<'a> TransactionPage<'a> {
    #[doc = r" Returned inclusive native index range, absent for a legacy whole response."]
    #[must_use]
    pub const fn indexes(&self) -> Option<(u64, u64)> {
        self.indexes
    }

    #[doc = r" Exact nested transaction message slices in response order."]
    #[must_use]
    pub fn rows(&self) -> &[TransactionRecord<'a>] {
        &self.rows
    }

    #[doc = r" Whether this empty response seals the current transaction enumeration."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[doc = r" One exact nested transaction message and its consensus-proven identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct TransactionRecord<'a> {
    pub(in crate::lnd_grpc) original: &'a [u8],
    pub(in crate::lnd_grpc) transaction_hash: Txid,
}

impl<'a> TransactionRecord<'a> {
    #[doc = r" Borrows the exact nested message bytes, preserving unknown fields."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Txid proven against the row's complete raw consensus transaction."]
    #[must_use]
    pub const fn transaction_hash(&self) -> Txid {
        self.transaction_hash
    }
}

impl fmt::Debug for ForwardPage<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForwardPage([redacted])")
    }
}

impl fmt::Debug for ForwardRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForwardRecord([redacted])")
    }
}

impl fmt::Debug for PaymentRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaymentRecord([redacted])")
    }
}

impl fmt::Debug for TransactionPage<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TransactionPage([redacted])")
    }
}

impl fmt::Debug for TransactionRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TransactionRecord([redacted])")
    }
}
