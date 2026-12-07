#![doc = r" Generic and family sync entry points."]

use std::env;

use crate::{
    args::connection::sync::SyncArgs,
    failure::caused_by,
    storage::{CliResult, Output},
};
use clams_engine::{
    CancellationToken, Engine,
    connections::{
        ConnectionSyncDisposition, ConnectionSyncError, ConnectionSyncInvocation,
        ConnectionSyncRequest, ConnectionSyncRow, ConnectionSyncSelection, ConnectionSyncSummary,
        SyncExecution, SyncRequestReason,
    },
};
use clams_ledger::ConnectionId;

use super::{family::sync_action, flags, render};

pub(in crate::connection) struct FamilySyncResult<'a> {
    pub row: ConnectionSyncRow,
    pub disposition: ConnectionSyncDisposition,
    pub execution: SyncExecution<'a>,
    #[doc = r" The display label of the selected connection, when configured."]
    pub connection_label: Option<String>,
    #[doc = r" The label of the onchain source the row's failure names, when it names one."]
    pub source_label: Option<String>,
    #[doc = r" The configure flag that saves this connection's credentials, when it has any."]
    pub configure_flag: Option<&'static str>,
    #[doc = r" Automatic post-sync journal processing result, if attempted."]
    pub journals: Option<super::auto_process::AutoProcessSummary>,
}

#[doc = r" A family sync that ran and returned its row, or the failed output of an"]
#[doc = r" invocation that failed before any row: the generic failed-disposition body with"]
#[doc = r" the failure for stderr."]
pub(in crate::connection) type FamilyOutcome<'a> = Result<FamilySyncResult<'a>, Output>;

#[doc = r" Syncs the one connection `selector` names, dispatched by its stored kind."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for a flag the stored kind does not accept, before any write or"]
#[doc = r" network access, or when the result cannot be rendered."]
pub(super) fn run_one<'a>(
    args: &SyncArgs,
    selector: &str,
    cancellation: &'a CancellationToken,
) -> CliResult<FamilyOutcome<'a>> {
    let cancelled = || cancellation.is_cancelled();
    let setup = || render::setup_error("invocation_setup_failed", cancelled());
    let mut execution = match args.timeout.fresh_execution(cancellation) {
        Ok(execution) => execution,
        Err(error) => return render::with_failure(setup(), error),
    };
    let material_base = match env::current_dir() {
        Ok(path) => path,
        Err(error) => {
            let error = caused_by(ConnectionSyncError::Internal)(error);
            return render::with_failure(setup(), error);
        }
    };
    let mut engine = match crate::book::open() {
        Ok(engine) => engine,
        Err(error) => {
            let opened = render::setup_error("book_open_failed", cancelled());
            return render::with_failure(opened, caused_by(ConnectionSyncError::Storage)(error));
        }
    };
    let connection = match selected_connection(&engine, selector, cancelled())? {
        Ok(connection) => connection,
        Err(failed) => return Ok(Err(failed)),
    };
    let descriptor = engine.read()?.connection_descriptor(connection)?.ok_or(
        ConnectionSyncError::InvalidRequest(SyncRequestReason::ConnectionNotFound),
    )?;
    flags::check(descriptor.connection.kind)?;
    let connection_label = descriptor
        .configuration
        .as_ref()
        .map(|record| record.configuration.label.clone());
    let configure_flag = super::configure_flag(&descriptor);
    let invocation = match invocation() {
        Ok(invocation) => invocation,
        Err(error) => {
            let error = caused_by(ConnectionSyncError::Internal)(error);
            return render::with_failure(setup(), error);
        }
    };
    let saved_proxy = engine.read()?.settings()?.tor_proxy;
    let request = ConnectionSyncRequest::new(
        ConnectionSyncSelection::One(connection),
        sync_action(args.full),
        invocation,
        material_base,
    )
    .with_tor_proxy(saved_proxy);
    let summary = match engine.sync_connections(&request, &mut execution, None) {
        Ok(summary) => summary,
        Err(error) => {
            let failure =
                super::name_configure(Box::new(error), connection, configure_flag, Some(error));
            return render::with_failure(render::engine_error(error, cancelled()), failure);
        }
    };
    let disposition = summary.disposition;
    let row = one_row(summary)?;
    let source_label = super::source_label::of_error(&engine.read()?, row.error_code)?;
    let journals = super::auto_process::maybe_process(
        &mut engine,
        std::slice::from_ref(&row),
        args.no_process,
        cancellation,
    );
    Ok(Ok(FamilySyncResult {
        row,
        disposition,
        execution,
        connection_label,
        source_label,
        configure_flag,
        journals,
    }))
}

pub(in crate::connection) struct EarlyFamilyStop<'row> {
    pub(in crate::connection) row: &'row ConnectionSyncRow,
    pub(in crate::connection) typed_prestart: bool,
    pub(in crate::connection) output: super::super::sync_control::SyncOutput<'row>,
}

pub(in crate::connection) fn early_family_stop(
    request: EarlyFamilyStop<'_>,
) -> CliResult<Option<Output>> {
    let EarlyFamilyStop {
        row,
        typed_prestart,
        mut output,
    } = request;
    if row.error_code.is_some()
        || row.status != clams_engine::connections::ConnectionSyncStatus::NotAttempted
        || !typed_prestart
        || row.stop.is_none()
    {
        return Ok(None);
    }
    output.stop = row.stop;
    Ok(Some(super::super::sync_control::sync_output(output)?))
}

#[doc = r" Syncs every active connection in turn with its saved credentials and renders each"]
#[doc = r" connection's outcome."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when the summary cannot be rendered."]
pub(super) fn run_all(args: &SyncArgs, cancellation: &CancellationToken) -> CliResult<Output> {
    let cancelled = || cancellation.is_cancelled();
    let setup = || render::setup_error("invocation_setup_failed", cancelled());
    let mut execution = match args.timeout.fresh_execution(cancellation) {
        Ok(execution) => execution,
        Err(error) => return render::failed_output(setup(), error),
    };
    let material_base = match env::current_dir() {
        Ok(path) => path,
        Err(error) => {
            return render::failed_output(setup(), caused_by(ConnectionSyncError::Internal)(error));
        }
    };
    let mut engine = match crate::book::open() {
        Ok(engine) => engine,
        Err(error) => {
            return render::failed_output(
                render::setup_error("book_open_failed", cancelled()),
                error,
            );
        }
    };
    let invocation = match invocation() {
        Ok(invocation) => invocation,
        Err(error) => return render::failed_output(setup(), error),
    };
    let saved_proxy = engine.read()?.settings()?.tor_proxy;
    let request = ConnectionSyncRequest::new(
        ConnectionSyncSelection::AllActive,
        sync_action(args.full),
        invocation,
        material_base,
    )
    .with_tor_proxy(saved_proxy);
    match engine.sync_connections(&request, &mut execution, None) {
        Ok(summary) => {
            let journals = super::auto_process::maybe_process(
                &mut engine,
                &summary.rows,
                args.no_process,
                cancellation,
            );
            let read = engine.read()?;
            let labels = super::source_label::of_rows(&read, &summary.rows)?;
            let mut connection_labels = std::collections::BTreeMap::new();
            for row in &summary.rows {
                if let Some(descriptor) = read.connection_descriptor(row.connection_id)?
                    && let Some(config) = descriptor.configuration
                {
                    connection_labels.insert(row.connection_id, config.configuration.label);
                }
            }
            let mut output =
                render::every_summary(&summary, args.full, &labels, &connection_labels)?;
            if let Some(journals) = journals.as_ref() {
                super::auto_process::apply_to_output(&mut output, journals);
            }
            Ok(output)
        }
        Err(error) => {
            render::failed_output(render::engine_error(error, cancelled()), Box::new(error))
        }
    }
}

fn selected_connection(
    engine: &Engine,
    selector: &str,
    cancelled: bool,
) -> CliResult<Result<ConnectionId, Output>> {
    let invalid = ConnectionSyncError::InvalidRequest(SyncRequestReason::InvalidSelection);
    match super::super::selector::find_connection(engine, selector) {
        Ok(Some(connection)) => Ok(Ok(connection)),
        Ok(None) => {
            let missing =
                ConnectionSyncError::InvalidRequest(SyncRequestReason::ConnectionNotFound);
            render::family_engine_error(missing, cancelled)
        }
        Err(error) => render::with_failure(render::engine_error(invalid, cancelled), error),
    }
}

fn invocation() -> CliResult<ConnectionSyncInvocation> {
    Ok(ConnectionSyncInvocation::new(super::super::timestamp_now()?))
}

fn one_row(mut summary: ConnectionSyncSummary) -> CliResult<ConnectionSyncRow> {
    if summary.rows.len() != 1 {
        return Err("single-connection sync returned an invalid row count".into());
    }
    summary
        .rows
        .pop()
        .ok_or_else(|| "single-connection sync returned no row".into())
}

pub(in crate::connection) fn check_family_row(row: &ConnectionSyncRow) -> CliResult<()> {
    if let Some(error) = row.error_code {
        return Err(Box::new(error));
    }
    if row.status == clams_engine::connections::ConnectionSyncStatus::Failed {
        return Err(Box::new(ConnectionSyncError::Internal));
    }
    Ok(())
}
