#![doc = "Selects native and mapped Lightning node archives with their declared history coverage."]

use super::{Bitcoin, Records, Row, Source};
use crate::projection::process::JournalSourceCoverage;
use crate::{Engine, EngineRead, ProjectionError};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

pub(super) fn core_ln(
    engine: &Engine,
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<Row>, ProjectionError> {
    let Some(ConnectionSettings::CoreLn(_)) = settings else {
        return Ok(None);
    };
    let Some(plan) =
        crate::connections::node_connection::archive_plan::archive_plan(engine, read, id)?
    else {
        return Ok(None);
    };
    let mut row = Row::new(plan.source, id, JournalSourceCoverage::Complete);
    row.records = Records::Archive(Box::new(plan));
    row.bitcoin = Some(Bitcoin::CoreLnNative);
    Ok(Some(row))
}

pub(super) fn csv(
    engine: &Engine,
    read: &EngineRead<'_>,
    descriptor: &crate::connections::ConnectionDescriptor,
) -> Result<Option<Row>, ProjectionError> {
    let Some(plan) = crate::connections::lightning_csv::archive::plan(engine, read, descriptor)?
    else {
        return Ok(None);
    };
    let mut row = Row::new(
        plan.source,
        plan.connection_id,
        JournalSourceCoverage::Partial,
    );
    row.records = Records::Archive(Box::new(plan));
    Ok(Some(row))
}

pub(super) fn lnd(
    engine: &Engine,
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<Row>, ProjectionError> {
    let Some(ConnectionSettings::Lnd(_)) = settings else {
        return Ok(None);
    };
    let Some(plan) =
        crate::connections::node_connection::archive_plan::archive_plan(engine, read, id)?
    else {
        return Ok(None);
    };
    let mut row = Row::new(plan.source, id, JournalSourceCoverage::Complete);
    row.records = Records::Archive(Box::new(plan));
    if let Some(source) = Source::capture_lnd(engine, id)? {
        if !source.scope.transaction_history_complete {
            row.outcome.coverage = JournalSourceCoverage::Partial;
        }
        row.bitcoin = Some(Bitcoin::Source(Box::new(source)));
    }
    Ok(Some(row))
}
