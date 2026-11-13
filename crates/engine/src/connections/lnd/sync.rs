#![doc = r" Cursor-driven LND sync: one checkpoint of records and cursors per thousand records."]

mod convert;
mod decode;
mod fetch;
mod finish;
mod indexed;
mod native;
mod pending;
mod stats;

pub use stats::{LndStream, LndSyncStats};

use super::{LndConnectionError, LndSyncCompletion, LndSyncProgress, LndSyncSession};
use crate::Engine;
use crate::connections::SyncExecution;
use crate::connections::full_resync::FullResync;
use bitcoin::Txid;
use bitcoin::secp256k1::PublicKey;
use clams_source::lnd_rest::TransactionPaginationMode;
use clams_storage_sqlite::api::catalogue::{LndConnectionConfiguration, LndTransport};
use clams_storage_sqlite::{LndCheckpoint, LndResume};
use std::collections::BTreeSet;

pub(super) const REORG_WINDOW_BLOCKS: u32 = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stage {
    Info,
    Invoices,
    PendingInvoices,
    Payments,
    Forwards,
    Transactions,
    OpenChannels,
    ClosedChannels,
    Done,
}

#[doc = r" In-memory position of one sync inside its stage list; durable state is the cursors."]
pub(crate) struct Progress {
    pub(super) stage: Stage,
    pub(super) peer: Option<PublicKey>,
    pub(super) mode: Option<TransactionPaginationMode>,
    pub(super) page_limit: u16,
    #[doc = r" LND `index_offset` of the next payment page once this sync has paged payments; the first"]
    #[doc = r" page of each sync starts just before the oldest stored in-flight payment instead."]
    pub(super) payment_offset: Option<u64>,
    pub(super) wrote: bool,
    pub(super) finished: bool,
    pub(super) fetched: BTreeSet<Txid>,
    pub(super) pending: Option<pending::PendingInvoices>,
    pub(super) highest_confirmed: u32,
    pub(super) stats: LndSyncStats,
    pub(super) full: Option<FullResync>,
}

impl Progress {
    pub(crate) fn new(settings: &LndConnectionConfiguration) -> Self {
        let needs_info =
            settings.transport == LndTransport::Lnc || settings.profile.includes_native();
        Self {
            stage: if needs_info {
                Stage::Info
            } else {
                Stage::Invoices
            },
            peer: None,
            mode: None,
            page_limit: super::PAGE_SIZE,
            payment_offset: None,
            wrote: false,
            finished: false,
            fetched: BTreeSet::new(),
            pending: None,
            highest_confirmed: 0,
            stats: LndSyncStats::default(),
            full: None,
        }
    }
}

pub(super) enum Flow {
    Return(LndSyncProgress),
    Continue,
}

impl LndSyncSession {
    pub(crate) fn authenticated_pairing_peer(&self) -> Option<PublicKey> {
        self.progress.peer
    }

    #[doc = r" Runs the next bounded unit of sync work: pages until a checkpoint holds enough records, then one commit."]
    #[doc = r""]
    #[doc = r" Every stage starts from the cursors stored in the archive and never from zero. A"]
    #[doc = r" failed request leaves the last committed checkpoint as the resume point."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects stale sessions, invalid responses, credentials and storage failures."]
    pub fn sync_step(
        &mut self,
        engine: &mut Engine,
        completion: &LndSyncCompletion,
        execution: &mut SyncExecution<'_>,
    ) -> Result<LndSyncProgress, LndConnectionError> {
        execution.require_source(self.state.connection.id)?;
        loop {
            if execution.cancellation_token().is_cancelled() {
                return Ok(LndSyncProgress::Cancelled);
            }
            let flow = match self.progress.stage {
                Stage::Done => {
                    self.finish(engine, completion)?;
                    return Ok(LndSyncProgress::TraversedPartial);
                }
                Stage::Info => self.info(execution)?,
                Stage::Invoices | Stage::Payments => self.indexed(engine, execution)?,
                Stage::PendingInvoices => self.pending_invoices(engine, execution)?,
                Stage::Forwards => self.forwards(engine, completion, execution)?,
                Stage::Transactions => self.transactions(engine, execution)?,
                Stage::OpenChannels | Stage::ClosedChannels => self.channels(engine, execution)?,
            };
            if let Flow::Return(progress) = flow {
                return Ok(progress);
            }
        }
    }

    #[doc = "What this session has committed into the archive so far."]
    #[must_use]
    pub fn sync_stats(&self) -> &LndSyncStats {
        &self.progress.stats
    }

    #[doc = "Commits one LND checkpoint; a running full resync holds back its cursors until completion."]
    pub(super) fn commit(
        &mut self,
        engine: &mut Engine,
        checkpoint: &mut LndCheckpoint,
    ) -> Result<(), LndConnectionError> {
        if let Some(full) = &mut self.progress.full {
            full.stage(checkpoint.completion.is_some(), &mut checkpoint.chain);
        }
        let written = engine.store.write_lnd_checkpoint(checkpoint)?;
        if written.records > 0 || written.cursors > 0 {
            self.progress.wrote = true;
            self.progress.stats.record(checkpoint, written.records);
        }
        Ok(())
    }

    fn converter(&self) -> convert::Converter {
        convert::Converter {
            transport: self.state.settings.transport,
            limits: super::archive::observations::source_limits(),
        }
    }

    #[doc = "Makes this session fetch the node's whole history again instead of resuming its stored cursors."]
    #[doc = ""]
    #[doc = "The stored cursors stay until the pass completes; its final checkpoint then stores the pass's"]
    #[doc = "cursors and removes every archived row the node no longer returned. A pass that stops early"]
    #[doc = "removes nothing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the book's revision cannot be read."]
    pub fn begin_full_resync(&mut self, engine: &Engine) -> Result<(), LndConnectionError> {
        self.progress.full = Some(FullResync::begin(&engine.store)?);
        Ok(())
    }

    pub(super) fn resume(&self, engine: &Engine) -> Result<LndResume, LndConnectionError> {
        Ok(match &self.progress.full {
            Some(full) => LndResume::from_cursors(full.held())?,
            None => engine.store.read_lnd_resume(self.state.connection.id)?,
        })
    }
}
