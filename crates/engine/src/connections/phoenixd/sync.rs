#![doc = "Fetches and checkpoints at most one Phoenixd payment page per call."]

use super::{
    PhoenixdConnectionError, PhoenixdRuntimeAccess, PhoenixdSyncSession, config, page, runtime,
    types::Active,
};
use crate::Engine;
use crate::cause::because;
use crate::connections::NativeSyncProgress;
use crate::connections::SyncExecution;
use clams_storage_sqlite::{
    PhoenixdCheckpoint, PhoenixdDirection, PhoenixdProgress, PhoenixdTraversal,
};
use std::time::Instant;

impl PhoenixdSyncSession {
    #[doc = r" Fetches and checkpoints at most one payment page, or reports why it cannot."]
    #[doc = r""]
    #[doc = r" Each direction requests `from = cursor` and pages with Phoenixd's own `limit` and"]
    #[doc = r" `offset`. Every page commits its payments, overwriting rows with the daemon's latest"]
    #[doc = r" answer, together with the traversal's `from` and next `offset`, so a sync stopped by its"]
    #[doc = r" deadline, cancellation or a failure continues at that page next time. A short page ends"]
    #[doc = r" the traversal: its commit advances the direction's cursor to the newest completion"]
    #[doc = r" time seen and clears the stored offset. A failed fetch, status or decode commits"]
    #[doc = r" nothing."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects changed bindings, provider failures, undecodable pages and storage failure."]
    pub fn step(
        &mut self,
        engine: &mut Engine,
        access: Option<&PhoenixdRuntimeAccess>,
        execution: &mut SyncExecution<'_>,
    ) -> Result<NativeSyncProgress, PhoenixdConnectionError> {
        execution.require_source(self.state.connection.id)?;
        if execution.cancellation_token().is_cancelled() {
            return Ok(NativeSyncProgress::Cancelled);
        }
        config::NATIVE.recheck(&engine.read()?, &self.state)?;
        if self.active.is_none() && !self.begin_next(engine)? {
            return Ok(NativeSyncProgress::TraversedPartial);
        }
        let Some(access) = access else {
            return Ok(NativeSyncProgress::NetworkRequired);
        };
        runtime::validate_access(self, access)?;
        self.fetch_and_commit(engine, access, execution)?;
        Ok(NativeSyncProgress::Advanced)
    }

    fn begin_next(&mut self, engine: &Engine) -> Result<bool, PhoenixdConnectionError> {
        if self.remaining.is_empty() {
            return Ok(false);
        }
        let direction = self.remaining.remove(0);
        let connection_id = self.state.connection.id;
        let traversal = if self.full.is_some() {
            PhoenixdTraversal {
                from: self.state.settings.history_from_millis,
                offset: 0,
                newest: None,
            }
        } else {
            match engine.store.phoenixd_traversal(connection_id, direction)? {
                Some(unfinished) => unfinished,
                None => self.fresh_traversal(engine, direction)?,
            }
        };
        self.active = Some(Active {
            direction,
            traversal,
        });
        Ok(true)
    }

    fn fresh_traversal(
        &self,
        engine: &Engine,
        direction: PhoenixdDirection,
    ) -> Result<PhoenixdTraversal, PhoenixdConnectionError> {
        let stored = engine
            .store
            .phoenixd_cursor(self.state.connection.id, direction)?
            .map(|cursor| cursor.completed_at_ms);
        let history_from = self.state.settings.history_from_millis;
        Ok(PhoenixdTraversal {
            from: stored.map_or(history_from, |cursor| cursor.max(history_from)),
            offset: 0,
            newest: stored,
        })
    }

    fn fetch_and_commit(
        &mut self,
        engine: &mut Engine,
        access: &PhoenixdRuntimeAccess,
        execution: &mut SyncExecution<'_>,
    ) -> Result<(), PhoenixdConnectionError> {
        let active = self
            .active
            .as_ref()
            .ok_or(PhoenixdConnectionError::StaleSession)?;
        let requests = page::requests(active)?;
        execution.admit(Instant::now())?;
        let fetched = access
            .client
            .fetch_until(&requests.transport, execution.deadline());
        let decoded = match fetched {
            Ok(response) if (200..300).contains(&response.status) => {
                page::decode(&requests.native, &response.body)
            }
            Ok(_) => Err(PhoenixdConnectionError::ProviderFailure),
            Err(error) => Err(because(PhoenixdConnectionError::ProviderFailure)(error)),
        }?;
        let checkpoint = self.plan_checkpoint(decoded)?;
        engine.store.write_phoenixd_checkpoint(&checkpoint)?;
        Ok(())
    }

    fn plan_checkpoint(
        &mut self,
        decoded: page::DecodedPage,
    ) -> Result<PhoenixdCheckpoint, PhoenixdConnectionError> {
        let page_size = u64::from(super::PAGE_SIZE);
        let active = self
            .active
            .as_mut()
            .ok_or(PhoenixdConnectionError::StaleSession)?;
        let direction = active.direction;
        let traversal = &mut active.traversal;
        traversal.newest = traversal.newest.max(decoded.newest_completed_at);
        let progress = if decoded.fills_limit {
            traversal.offset = traversal
                .offset
                .checked_add(page_size)
                .ok_or(PhoenixdConnectionError::InvalidConfiguration)?;
            PhoenixdProgress::Continue(*traversal)
        } else {
            let newest = traversal.newest;
            self.active = None;
            PhoenixdProgress::Complete(newest)
        };
        let (progress, full_pass) = self.full_progress(direction, progress);
        Ok(PhoenixdCheckpoint {
            connection_id: self.state.connection.id,
            direction,
            payments: decoded.payments,
            progress,
            full_pass,
        })
    }

    #[doc = "During a full resync, holds the position back until the last direction finishes, then stores"]
    #[doc = "both directions' cursors and finishes the pass. Outside a full resync, `progress` is kept."]
    fn full_progress(
        &mut self,
        direction: PhoenixdDirection,
        progress: PhoenixdProgress,
    ) -> (PhoenixdProgress, Option<clams_storage_sqlite::FullPass>) {
        let Some(full) = &mut self.full else {
            return (progress, None);
        };
        let PhoenixdProgress::Complete(newest) = progress else {
            return (PhoenixdProgress::Hold, Some(full.resync.pass(false)));
        };
        match direction {
            PhoenixdDirection::Incoming => full.incoming = newest,
            PhoenixdDirection::Outgoing => full.outgoing = newest,
        }
        if !self.remaining.is_empty() {
            return (PhoenixdProgress::Hold, Some(full.resync.pass(false)));
        }
        (
            PhoenixdProgress::Replace {
                incoming: full.incoming,
                outgoing: full.outgoing,
            },
            Some(full.resync.pass(true)),
        )
    }

    #[doc = "Makes this session fetch both payment lists again from the configured history start instead of"]
    #[doc = "resuming the stored cursors."]
    #[doc = ""]
    #[doc = "The stored cursors stay until both directions finish; the last page then stores the new cursors"]
    #[doc = "and removes every archived payment the daemon no longer returned. A pass that stops early"]
    #[doc = "removes nothing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the book's revision cannot be read."]
    pub fn begin_full_resync(&mut self, engine: &Engine) -> Result<(), PhoenixdConnectionError> {
        self.full = Some(super::types::FullPhoenixd {
            resync: crate::connections::full_resync::FullResync::begin(&engine.store)?,
            incoming: None,
            outgoing: None,
        });
        Ok(())
    }
}
