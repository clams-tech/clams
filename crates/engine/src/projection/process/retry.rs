#![doc = r" The unchanged-root probe: whether the active generation already covers everything the next build would read."]

use super::{ProcessJournalsReceipt, ProcessPublicationStatus, outcomes};
use crate::projection::{Engine, ProjectionError};
use clams_storage_sqlite::api::{PublishedGeneration, RootInfo};

#[doc = r" Whether the active generation was built from exactly the root, chart and code that"]
#[doc = r" exist now."]
fn generation_is_current(active: &PublishedGeneration, root: &RootInfo) -> bool {
    active.covered_revision == root.data_revision
        && active.chart_revision == root.chart_revision
        && active.code_version == crate::projection::code_version::current()
}

#[doc = r" Returns the receipt of the active generation when nothing it was built from has changed:"]
#[doc = r" no write transaction and no new generation."]
pub(super) fn unchanged(
    engine: &Engine,
) -> Result<Option<ProcessJournalsReceipt>, ProjectionError> {
    let read = engine.read().map_err(ProjectionError::SourceStorage)?;
    let root = read.root_info().map_err(ProjectionError::SourceStorage)?;
    let Some(active) = read
        .active_generation()
        .map_err(ProjectionError::SourceStorage)?
    else {
        return Ok(None);
    };
    let refresh_metadata_issues = read
        .view()
        .metadata_review_issues_need_refresh()
        .map_err(ProjectionError::SourceStorage)?;
    drop(read);
    if !generation_is_current(&active, &root) || refresh_metadata_issues {
        return Ok(None);
    }
    Ok(Some(ProcessJournalsReceipt {
        publication: ProcessPublicationStatus::Unchanged,
        sources: outcomes::derive(engine)?,
        published: active,
    }))
}
