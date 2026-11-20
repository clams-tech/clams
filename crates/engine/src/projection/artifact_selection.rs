#![doc = "Selection of the current published accounting generation."]

use super::{CancellationToken, Engine, ProjectionError, PublishedGeneration};

impl Engine {
    pub(crate) fn select_active_generation_from_read(
        read: &clams_storage_sqlite::SqliteReadView,
        cancellation: &CancellationToken,
    ) -> Result<PublishedGeneration, ProjectionError> {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        let active = read
            .active_generation()
            .map_err(ProjectionError::SourceStorage)?
            .ok_or(ProjectionError::InvalidRequest(
                "there is no active journal generation; run clams-cli journals process to publish one",
            ))?;
        let root = read.root_info().map_err(ProjectionError::SourceStorage)?;
        if super::dirty::generation_is_stale(read, &active, &root)
            .map_err(ProjectionError::SourceStorage)?
        {
            return Err(ProjectionError::InvalidRequest(
                "active journal generation is stale; run `journals process`",
            ));
        }
        Ok(active)
    }
}
