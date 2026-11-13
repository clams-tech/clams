#![doc = r" CLN stream names and cursor values."]

use crate::api::StorageError;

use super::{
    chain_checkpoint::SourceCursor,
    lnd_cursor::{entry, words},
};

#[doc = "Stream name of the invoice cursor."]
pub const CLN_INVOICE_STREAM: &str = "cln.invoices";
#[doc = "Stream name of the send-payment cursor."]
pub const CLN_PAYMENT_STREAM: &str = "cln.payments";
#[doc = "Stream name of the forward cursor."]
pub const CLN_FORWARD_STREAM: &str = "cln.forwards";
#[doc = "Stream name of the channel-movement cursor."]
pub const CLN_CHANNEL_MOVE_STREAM: &str = "cln.channel_moves";
#[doc = "Stream name of the chain-movement cursor."]
pub const CLN_CHAIN_MOVE_STREAM: &str = "cln.chain_moves";
#[doc = "Stream name of the node-reported tip height."]
pub const CLN_TIP_STREAM: &str = "cln.tip";
#[doc = "Stream name of the completed-sync marker."]
pub const CLN_SYNC_STREAM: &str = "cln.sync";

#[doc = "One native index-paged stream of a Core Lightning node."]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ClnStream {
    #[doc = "`listinvoices` by updated index."]
    Invoices,
    #[doc = "`listsendpays` by updated index."]
    Payments,
    #[doc = "`listforwards` by updated index."]
    Forwards,
    #[doc = "`listchannelmoves` by created index."]
    ChannelMoves,
    #[doc = "`listchainmoves` by created index."]
    ChainMoves,
}

impl ClnStream {
    #[doc = "The source-cursor stream name."]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Invoices => CLN_INVOICE_STREAM,
            Self::Payments => CLN_PAYMENT_STREAM,
            Self::Forwards => CLN_FORWARD_STREAM,
            Self::ChannelMoves => CLN_CHANNEL_MOVE_STREAM,
            Self::ChainMoves => CLN_CHAIN_MOVE_STREAM,
        }
    }
}

#[doc = "Resume point of one stream: the inclusive native index the next request starts at."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClnCursor {
    #[doc = "Stream the position belongs to."]
    pub stream: ClnStream,
    #[doc = "Next inclusive native index, as the node's last page returned it."]
    pub next_start: u64,
}

impl ClnCursor {
    #[doc = "The cursor as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(self.stream.name(), &[self.next_start])
    }

    pub(super) fn decode(stream: ClnStream, bytes: &[u8]) -> Result<Self, StorageError> {
        let [next_start] = words(bytes, "Core Lightning stream cursor")?;
        Ok(Self { stream, next_start })
    }
}

#[doc = "Height the node reported as its chain tip at the last completed sync."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClnTip {
    #[doc = "Tip height."]
    pub height: u32,
}

impl ClnTip {
    #[doc = "The tip as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(CLN_TIP_STREAM, &[u64::from(self.height)])
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let [height] = words(bytes, "Core Lightning tip")?;
        Ok(Self {
            height: u32::try_from(height)
                .map_err(StorageError::invalid_because("Core Lightning tip height"))?,
        })
    }
}

#[doc = "Marks that a sync reached the end of every stream it covers."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClnSyncMark {
    #[doc = "Completion time in Unix seconds."]
    pub completed_at: u64,
    #[doc = "Opaque code of the stream profile the completed sync covered."]
    pub profile: u64,
}

impl ClnSyncMark {
    #[doc = "The marker as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(CLN_SYNC_STREAM, &[self.completed_at, self.profile])
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let [completed_at, profile] = words(bytes, "Core Lightning sync marker")?;
        Ok(Self {
            completed_at,
            profile,
        })
    }
}
