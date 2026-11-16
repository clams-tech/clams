#![doc = r" Channel snapshot rows and their bounded snapshot containers."]

use crate::SourceRecordId;
use bitcoin::OutPoint;
use std::fmt;

#[doc = r" One exact nested channel row and its request-selected dataset identity."]
#[derive(Clone, PartialEq, Eq)]
pub struct ChannelRecord<'a> {
    pub(in crate::lnd_grpc) original: &'a [u8],
    pub(in crate::lnd_grpc) funding_outpoint: OutPoint,
    pub(in crate::lnd_grpc) short_channel_id: Option<u64>,
    pub(in crate::lnd_grpc) source_id: SourceRecordId,
}

impl<'a> ChannelRecord<'a> {
    #[doc = r" Borrows the exact nested message bytes, preserving unknown fields."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Canonical non-null funding outpoint parsed from `channel_point`."]
    #[must_use]
    pub const fn funding_outpoint(&self) -> OutPoint {
        self.funding_outpoint
    }

    #[doc = r" The nonzero LND `chan_id` (short channel ID) the row reports, if any."]
    #[must_use]
    pub const fn short_channel_id(&self) -> Option<u64> {
        self.short_channel_id
    }

    #[doc = r" `lnd-open-channel:<outpoint>` or `lnd-closed-channel:<outpoint>`,"]
    #[doc = r" matching the REST profile's identity for the same row."]
    #[must_use]
    pub const fn source_id(&self) -> &SourceRecordId {
        &self.source_id
    }
}

#[doc = r" A structurally checked snapshot of current open channels."]
#[derive(Clone, PartialEq, Eq)]
pub struct OpenChannelSnapshot<'a> {
    pub(in crate::lnd_grpc) rows: Vec<ChannelRecord<'a>>,
}

impl<'a> OpenChannelSnapshot<'a> {
    #[doc = r" Exact nested channel message slices in response order."]
    #[must_use]
    pub fn rows(&self) -> &[ChannelRecord<'a>] {
        &self.rows
    }

    #[doc = r" Whether this response reports no open channels."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[doc = r" A structurally checked snapshot of current closed channels."]
#[derive(Clone, PartialEq, Eq)]
pub struct ClosedChannelSnapshot<'a> {
    pub(in crate::lnd_grpc) rows: Vec<ChannelRecord<'a>>,
}

impl<'a> ClosedChannelSnapshot<'a> {
    #[doc = r" Exact nested closed-channel message slices in response order."]
    #[must_use]
    pub fn rows(&self) -> &[ChannelRecord<'a>] {
        &self.rows
    }

    #[doc = r" Whether this response reports no closed channels."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

impl fmt::Debug for ChannelRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChannelRecord([redacted])")
    }
}

impl fmt::Debug for OpenChannelSnapshot<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OpenChannelSnapshot([redacted])")
    }
}

impl fmt::Debug for ClosedChannelSnapshot<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClosedChannelSnapshot([redacted])")
    }
}
