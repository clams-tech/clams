#![doc = "Prunes orphaned event metadata after verifying that journals are fresh."]

use clams_storage_sqlite::api::event_metadata::PruneOrphansOutcome;

use super::EventAnnotationError;
use crate::{CancellationToken, Engine, WriteMode};

#[doc = "Whether orphan pruning commits its deletion or previews it without writing."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PruneMode {
    #[doc = "Delete every orphaned metadata record."]
    Apply,
    #[doc = "Report every orphaned metadata record that would be deleted without writing."]
    Preview,
}

impl Engine {
    #[doc = "Removes every orphaned event metadata record once journals are fresh."]
    #[doc = "Refuses to run when journals are missing or stale so metadata waiting to reattach is never lost."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns unavailable/stale journal errors or storage failures without partial writes."]
    pub fn prune_orphaned_event_metadata(
        &mut self,
        mode: PruneMode,
    ) -> Result<PruneOrphansOutcome, EventAnnotationError> {
        Self::select_active_generation_from_read(
            self.read()?.view(),
            &CancellationToken::default(),
        )
        .map_err(crate::JournalReadError::from)?;
        let write_mode = match mode {
            PruneMode::Apply => WriteMode::Apply,
            PruneMode::Preview => WriteMode::DryRun,
        };
        Ok(self.store.prune_orphaned_event_metadata(write_mode)?)
    }
}
