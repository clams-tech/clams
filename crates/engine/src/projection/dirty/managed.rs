#![doc = r" Seeds the managed-balance units an incremental build redoes: each plugin connection's stored and current units, for the connections whose data moved, or for all of them when one needs every unit or was removed."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::{
    MAX_PLUGIN_PAGE_ROWS, UNIT_KIND_MANAGED_BALANCE, managed_balance_unit, plugin_exchange_unit,
};

use super::{Pending, seed};
use crate::{Engine, ProjectionError};

fn storage<T>(
    result: Result<T, clams_storage_sqlite::api::StorageError>,
) -> Result<T, ProjectionError> {
    result.map_err(ProjectionError::SourceStorage)
}

#[doc = r" Adds the managed-balance units the build redoes to `pending`, and names the active plugin connections"]
#[doc = r" whose unlinked activities it replans."]
#[doc = r""]
#[doc = r" A plugin connection whose data moved redoes the units its stored journals and issues have and the"]
#[doc = r" units its activities have now, so an activity whose transfer link key changed or that was deleted"]
#[doc = r" replans its former partners. Every plugin connection does when one is new, changed policy,"]
#[doc = r" configuration or state, lost an archive row, or a removed connection left managed-balance units."]
pub(super) fn extend(engine: &Engine, pending: &mut Pending) -> Result<(), ProjectionError> {
    let mut units = Vec::new();
    for (connection, _) in &pending.removed {
        units.extend(storage(
            engine
                .store
                .managed_balance_units_of_connection(*connection),
        )?);
    }
    let plugins = pending
        .sources
        .iter()
        .filter(|source| source.plugin)
        .collect::<Vec<_>>();
    let every = !units.is_empty()
        || plugins
            .iter()
            .any(|source| seed::needs_every_unit(source, pending.covered_revision));
    let mut managed = Vec::new();
    for source in plugins {
        if !every && !seed::data_moved(source) {
            continue;
        }
        units.extend(storage(
            engine
                .store
                .managed_balance_units_of_connection(source.connection_id),
        )?);
        if source.active {
            units.extend(current_units(engine, source.connection_id)?);
            units.push(plugin_exchange_unit(source.connection_id));
            managed.push(source.connection_id);
        }
    }
    pending.managed = managed;
    pending.units.extend(
        units
            .into_iter()
            .map(|unit| (UNIT_KIND_MANAGED_BALANCE, unit)),
    );
    Ok(())
}

#[doc = r" The managed-balance units of the connection's stored activities, read a bounded page at a time."]
fn current_units(
    engine: &Engine,
    connection: ConnectionId,
) -> Result<Vec<Vec<u8>>, ProjectionError> {
    let mut units = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = storage(engine.store.managed_activities_page(
            connection,
            after.as_deref(),
            MAX_PLUGIN_PAGE_ROWS,
        ))?;
        let Some(last) = page.last() else {
            return Ok(units);
        };
        after = Some(last.source_event_id().to_owned());
        units.extend(page.iter().map(managed_balance_unit));
    }
}
