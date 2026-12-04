#![doc = "Selects native and mapped Lightning node archives with their declared history coverage."]

use super::{Bitcoin, Records, Row, Source};
use crate::projection::process::JournalSourceCoverage;
use crate::{Engine, EngineRead, ProjectionError};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

fn select_node(
    engine: &Engine,
    read: &EngineRead<'_>,
    id: ConnectionId,
    completed: bool,
) -> Result<Option<Row>, ProjectionError> {
    let Some(plan) =
        crate::connections::node_connection::archive_plan::archive_plan(engine, read, id)?
    else {
        return Ok(None);
    };
    let coverage = if completed {
        JournalSourceCoverage::Complete
    } else {
        JournalSourceCoverage::Unknown
    };
    let mut row = Row::new(plan.source, id, coverage);
    row.records = Records::Archive(Box::new(plan));
    Ok(Some(row))
}

pub(super) fn core_ln(
    engine: &Engine,
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<Row>, ProjectionError> {
    if !matches!(settings, Some(ConnectionSettings::CoreLn(_)) | None) {
        return Ok(None);
    }
    let completed = engine
        .store
        .read_cln_resume(id)
        .map_err(ProjectionError::SourceStorage)?
        .completed_at
        .is_some();
    let Some(mut row) = select_node(engine, read, id, completed)? else {
        return Ok(None);
    };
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
        JournalSourceCoverage::Unknown,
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
    if !matches!(settings, Some(ConnectionSettings::Lnd(_)) | None) {
        return Ok(None);
    }
    let completed = engine
        .store
        .read_lnd_resume(id)
        .map_err(ProjectionError::SourceStorage)?
        .completed_at
        .is_some();
    let Some(mut row) = select_node(engine, read, id, completed)? else {
        return Ok(None);
    };
    if let Some(source) = Source::capture_lnd(engine, id)? {
        if row.outcome.coverage == JournalSourceCoverage::Complete
            && !source.scope.transaction_history_complete
        {
            row.outcome.coverage = JournalSourceCoverage::Partial;
        }
        row.bitcoin = Some(Bitcoin::Source(Box::new(source)));
    }
    Ok(Some(row))
}
