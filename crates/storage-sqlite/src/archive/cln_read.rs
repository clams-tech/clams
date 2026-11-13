#![doc = r" Resume positions read from the stored CLN cursors."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;

use super::chain_checkpoint::SourceCursor;
use super::cln_cursor::{
    CLN_SYNC_STREAM, CLN_TIP_STREAM, ClnCursor, ClnStream, ClnSyncMark, ClnTip,
};
use crate::SqliteStorage;

#[doc = "Where the next Core Lightning sync starts, read from the archive alone."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ClnResume {
    #[doc = "Next invoice index; zero before the first stored page."]
    pub invoices: u64,
    #[doc = "Next send-payment index; zero before the first stored page."]
    pub payments: u64,
    #[doc = "Next forward index; zero before the first stored page."]
    pub forwards: u64,
    #[doc = "Next channel-movement index; zero before the first stored page."]
    pub channel_moves: u64,
    #[doc = "Next chain-movement index; zero before the first stored page."]
    pub chain_moves: u64,
    #[doc = "Tip height the node reported at the last completed sync."]
    pub tip: Option<u32>,
    #[doc = "Completion time of the last sync that reached the end of every stream."]
    pub completed_at: Option<u64>,
    #[doc = "Profile code of the last completed sync."]
    pub profile: Option<u64>,
}

impl ClnResume {
    #[doc = "The stored next index of `stream`, or zero when none was stored."]
    #[must_use]
    pub const fn next_start(&self, stream: ClnStream) -> u64 {
        match stream {
            ClnStream::Invoices => self.invoices,
            ClnStream::Payments => self.payments,
            ClnStream::Forwards => self.forwards,
            ClnStream::ChannelMoves => self.channel_moves,
            ClnStream::ChainMoves => self.chain_moves,
        }
    }
}

impl ClnResume {
    #[doc = "Where a full resync continues from the cursors it holds in memory; a stream it has not reached starts from zero."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on a malformed cursor."]
    pub fn from_cursors(cursors: &[SourceCursor]) -> Result<Self, StorageError> {
        Self::decode(|stream| {
            Ok(cursors
                .iter()
                .find(|cursor| cursor.stream == stream)
                .map(|cursor| cursor.cursor.clone()))
        })
    }

    fn decode(
        cursor: impl Fn(&str) -> Result<Option<Vec<u8>>, StorageError>,
    ) -> Result<Self, StorageError> {
        let next = |stream: ClnStream| -> Result<u64, StorageError> {
            cursor(stream.name())?
                .map(|bytes| ClnCursor::decode(stream, &bytes))
                .transpose()
                .map(|cursor| cursor.map_or(0, |cursor| cursor.next_start))
        };
        let mark = cursor(CLN_SYNC_STREAM)?
            .map(|bytes| ClnSyncMark::decode(&bytes))
            .transpose()?;
        Ok(Self {
            invoices: next(ClnStream::Invoices)?,
            payments: next(ClnStream::Payments)?,
            forwards: next(ClnStream::Forwards)?,
            channel_moves: next(ClnStream::ChannelMoves)?,
            chain_moves: next(ClnStream::ChainMoves)?,
            tip: cursor(CLN_TIP_STREAM)?
                .map(|bytes| ClnTip::decode(&bytes))
                .transpose()?
                .map(|tip| tip.height),
            completed_at: mark.map(|mark| mark.completed_at),
            profile: mark.map(|mark| mark.profile),
        })
    }
}

impl SqliteStorage {
    #[doc = "Loads the stored Core Lightning cursors, tip and completion marker."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored cursor."]
    pub fn read_cln_resume(&self, connection_id: ConnectionId) -> Result<ClnResume, StorageError> {
        ClnResume::decode(|stream| self.stream_cursor(connection_id, stream))
    }
}
