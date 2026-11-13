#![doc = r" Whether the active generation no longer covers what a journal build would read now."]

use clams_storage_sqlite::SqliteReadView;
use clams_storage_sqlite::api::{PublishedGeneration, RootInfo, StorageError};

use super::seed::{data_moved, needs_every_unit};

#[doc = r" Whether the generation was built at another chart revision or code version, or from"]
#[doc = r" other connections or other connection data, policy, configuration or activity than the snapshot has,"]
#[doc = r" or before statement events that are stored now. Notes, tags and other"]
#[doc = r" presentation edits do not stale a generation."]
pub(crate) fn generation_is_stale(
    view: &SqliteReadView,
    active: &PublishedGeneration,
    root: &RootInfo,
) -> Result<bool, StorageError> {
    if active.chart_revision != root.chart_revision
        || active.code_version != crate::projection::code_version::current()
    {
        return Ok(true);
    }
    let covered = active.covered_revision.0;
    let moved = view
        .connection_sources()?
        .iter()
        .any(|source| needs_every_unit(source, covered) || data_moved(source));
    Ok(moved
        || !view.removed_sources()?.is_empty()
        || !view.dirty_statement_units(covered)?.is_empty())
}
