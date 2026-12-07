#![doc = "Selection of the current published accounting generation."]

use super::{
    CancellationToken, Engine, JournalGenerationError, ProjectionError, PublishedGeneration,
};
use crate::StalePolicy;

impl Engine {
    pub(crate) fn select_active_generation_from_read(
        read: &clams_storage_sqlite::SqliteReadView,
        cancellation: &CancellationToken,
    ) -> Result<PublishedGeneration, ProjectionError> {
        Self::select_generation_from_read(read, StalePolicy::Reject, cancellation)
    }

    pub(crate) fn select_generation_from_read(
        read: &clams_storage_sqlite::SqliteReadView,
        stale_policy: StalePolicy,
        cancellation: &CancellationToken,
    ) -> Result<PublishedGeneration, ProjectionError> {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        let active = read
            .active_generation()
            .map_err(ProjectionError::SourceStorage)?
            .ok_or(ProjectionError::Generation(JournalGenerationError::Missing))?;
        if stale_policy == StalePolicy::Allow {
            return Ok(active);
        }
        let root = read.root_info().map_err(ProjectionError::SourceStorage)?;
        if super::dirty::generation_is_stale(read, &active, &root)
            .map_err(ProjectionError::SourceStorage)?
        {
            return Err(ProjectionError::Generation(JournalGenerationError::Stale));
        }
        Ok(active)
    }
}
