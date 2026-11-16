#![doc = r" Seeds an incremental build from what changed since the active generation, before movements are refreshed."]

use clams_storage_sqlite::ConnectionSource;

use super::Pending;
use crate::{Engine, ProjectionError};

fn storage<T>(
    result: Result<T, clams_storage_sqlite::api::StorageError>,
) -> Result<T, ProjectionError> {
    result.map_err(ProjectionError::SourceStorage)
}

#[doc = r" Whether anything but archive rows moved: the connection is new, its activity, policy or configuration"]
#[doc = r" changed, or an archive row of it was deleted."]
pub(super) fn needs_every_unit(source: &ConnectionSource, covered_revision: u64) -> bool {
    source.previous.as_ref().is_none_or(|previous| {
        source.active != previous.active
            || source.policy_revision != previous.policy_revision
            || source.configuration_revision != previous.configuration_revision
            || source.removal_revision > covered_revision
    })
}

#[doc = r" Whether the connection's archive data moved since the last generation recorded it."]
pub(super) fn data_moved(source: &ConnectionSource) -> bool {
    source
        .previous
        .as_ref()
        .is_some_and(|previous| previous.data_revision != source.data_revision)
}

pub(super) fn find(engine: &Engine, covered_revision: u64) -> Result<Pending, ProjectionError> {
    let store = &engine.store;
    let mut pending = Pending {
        covered_revision,
        sources: storage(store.connection_sources())?,
        removed: storage(store.removed_sources())?,
        ..Pending::default()
    };
    let sources = pending.sources.clone();
    let mut old = Vec::new();
    super::managed::extend(engine, &mut pending)?;
    for source in &sources {
        if needs_every_unit(source, covered_revision) {
            old.extend(every_unit(engine, &mut pending, source)?);
        } else if data_moved(source) {
            pending.stamped.push(source.connection_id);
            old.extend(storage(
                store.movements_stamped_after(source.connection_id, covered_revision),
            )?);
        }
    }
    super::liquid::extend(engine, &mut pending, &mut old)?;
    let removed = pending.removed.clone();
    for (connection, _) in &removed {
        let units = storage(store.journal_units_of_connection(*connection))?;
        pending.units.extend(units);
    }
    pending
        .units
        .extend(storage(store.dirty_statement_units(covered_revision))?);
    pending.keys = storage(store.link_keys_of(&old))?;
    Ok(pending)
}

#[doc = r" Marks every unit the connection has or had dirty: its stored journals' units now, and all of its movements"]
#[doc = r" once they are current. Returns the movements it has now, whose link keys are the earlier ones."]
pub(super) fn every_unit(
    engine: &Engine,
    pending: &mut Pending,
    source: &ConnectionSource,
) -> Result<Vec<clams_storage_sqlite::MovementRef>, ProjectionError> {
    let store = &engine.store;
    pending.units.extend(storage(
        store.journal_units_of_connection(source.connection_id),
    )?);
    pending.every.push(source.connection_id);
    storage(store.movements_of(source.connection_id))
}
