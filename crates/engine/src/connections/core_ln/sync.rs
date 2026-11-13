#![doc = r" Cursor-driven Core Lightning sync: one checkpoint of records and cursors per thousand records."]

mod convert;
mod decode;
mod fetch;
mod pages;
mod snapshots;
mod stats;

pub(super) use snapshots::profile_code;
pub use stats::{CoreLnStream, CoreLnSyncStats};

use super::{CoreLnConnectionError, CoreLnSyncCompletion, CoreLnSyncProgress, CoreLnSyncSession};
use crate::Engine;
use crate::connections::SyncExecution;
use crate::connections::full_resync::FullResync;
use clams_storage_sqlite::api::catalogue::{CoreLnConnectionConfiguration, CoreLnSyncProfile};
use clams_storage_sqlite::{ClnCheckpoint, ClnResume, ClnStream};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stage {
    Info,
    Snapshots,
    Stream(ClnStream),
    Finish,
    Done,
}

#[doc = r" In-memory position of one sync inside its stage list; durable state is the cursors."]
pub(crate) struct Progress {
    pub(super) stage: Stage,
    pub(super) tip: Option<u32>,
    pub(super) snapshots: Option<ClnCheckpoint>,
    pub(super) wrote: bool,
    pub(super) stats: CoreLnSyncStats,
    pub(super) full: Option<FullResync>,
}

const SETTLEMENT: [ClnStream; 3] = [
    ClnStream::Invoices,
    ClnStream::Forwards,
    ClnStream::Payments,
];
const WITH_MOVES: [ClnStream; 5] = [
    ClnStream::ChannelMoves,
    ClnStream::ChainMoves,
    ClnStream::Invoices,
    ClnStream::Forwards,
    ClnStream::Payments,
];

pub(super) fn streams(profile: CoreLnSyncProfile) -> &'static [ClnStream] {
    match profile {
        CoreLnSyncProfile::SettlementHistory => &SETTLEMENT,
        CoreLnSyncProfile::SettlementAndNativeMovements
        | CoreLnSyncProfile::SettlementAndNativeMovementsAndPeerChannels
        | CoreLnSyncProfile::NativeHistory => &WITH_MOVES,
    }
}

pub(super) fn after(settings: &CoreLnConnectionConfiguration, stream: ClnStream) -> Stage {
    let list = streams(settings.sync_profile);
    list.iter()
        .position(|candidate| *candidate == stream)
        .and_then(|index| index.checked_add(1))
        .and_then(|index| list.get(index))
        .map_or(Stage::Finish, |next| Stage::Stream(*next))
}

impl Progress {
    pub(crate) fn new() -> Self {
        Self {
            stage: Stage::Info,
            tip: None,
            snapshots: None,
            wrote: false,
            stats: CoreLnSyncStats::default(),
            full: None,
        }
    }
}

pub(super) enum Flow {
    Return(CoreLnSyncProgress),
    Continue,
}

impl CoreLnSyncSession {
    #[doc = r" Runs the next bounded unit of sync work: pages until a checkpoint holds enough records, then one commit."]
    #[doc = r""]
    #[doc = r" Every stream starts from the cursors stored in the archive and never from zero. A"]
    #[doc = r" failed request leaves the last committed checkpoint as the resume point."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects stale sessions, invalid responses and storage failures."]
    pub fn sync_step(
        &mut self,
        engine: &mut Engine,
        completion: &CoreLnSyncCompletion,
        execution: &mut SyncExecution<'_>,
    ) -> Result<CoreLnSyncProgress, CoreLnConnectionError> {
        execution.require_source(self.state.connection.id)?;
        while !execution.cancellation_token().is_cancelled() {
            if let Flow::Return(progress) = self.advance(engine, completion, execution)? {
                return Ok(progress);
            }
        }
        Ok(CoreLnSyncProgress::Cancelled)
    }

    fn advance(
        &mut self,
        engine: &mut Engine,
        completion: &CoreLnSyncCompletion,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, CoreLnConnectionError> {
        match self.progress.stage {
            Stage::Done => Ok(Flow::Return(CoreLnSyncProgress::TraversedPartial)),
            Stage::Info => self.info(execution),
            Stage::Snapshots => self.snapshots(engine, execution),
            Stage::Stream(stream) => self.stream(engine, execution, stream),
            Stage::Finish => self.finish(engine, completion),
        }
    }

    #[doc = "What this session has committed into the archive so far."]
    #[must_use]
    pub fn sync_stats(&self) -> &CoreLnSyncStats {
        &self.progress.stats
    }

    #[doc = "Makes this session list every Core Lightning stream from its first index again."]
    #[doc = ""]
    #[doc = "Until the completion mark commits, the stored cursors are left alone; that last checkpoint"]
    #[doc = "replaces them with the new ones, clearing the cursor of a stream that listed nothing, and deletes"]
    #[doc = "the archived records the node did not list. Stopping earlier"]
    #[doc = "deletes nothing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the book's revision cannot be read."]
    pub fn begin_full_resync(&mut self, engine: &Engine) -> Result<(), CoreLnConnectionError> {
        self.progress.full = Some(FullResync::begin(&engine.store)?);
        Ok(())
    }

    pub(super) fn resume(&self, engine: &Engine) -> Result<ClnResume, CoreLnConnectionError> {
        Ok(match &self.progress.full {
            Some(full) => ClnResume::from_cursors(full.held())?,
            None => engine.store.read_cln_resume(self.state.connection.id)?,
        })
    }

    #[doc = "Commits one checkpoint, staged by the full resync when one runs."]
    pub(super) fn commit(
        &mut self,
        engine: &mut Engine,
        checkpoint: &mut ClnCheckpoint,
    ) -> Result<(), CoreLnConnectionError> {
        if let Some(full) = &mut self.progress.full {
            let finish = checkpoint.completion.is_some();
            full.stage(finish, &mut checkpoint.chain);
            checkpoint.completion_required |= finish;
        }
        let written = engine.store.write_cln_checkpoint(checkpoint)?;
        if written.records > 0 || written.cursors > 0 {
            self.progress.wrote = true;
            self.progress.stats.record(checkpoint, written.records);
        }
        Ok(())
    }

    fn converter() -> convert::Converter {
        convert::Converter {
            limits: super::archive::observations::source_limits(),
        }
    }
}
