#![doc = r" Saves and describes the statement mapping of a Custom connection."]

use clams_engine::{
    LocalEngine,
    connections::{ConnectionCredentials, ConnectionSetup, ConnectionSetupError},
};
use clams_ledger::ConnectionId;
use clams_source::csv_mapping::{StatementMapping, decode_statement_mapping};
use clams_storage_sqlite::api::{
    ConnectionKind,
    catalogue::{ConnectionSettings, CustomConnectionConfiguration},
};
use serde_json::{Value, json};

use super::template;
use crate::{
    args::connection::{custom::MappingArgs, update::UpdateArgs},
    connection::configure::{self, Configured},
    storage::{CliResult, Output},
    write_status::WriteStatus,
};

#[doc = r" The Custom settings of the mapping `args` names."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the mapping's read error."]
pub(in crate::connection) fn setup(args: &MappingArgs) -> CliResult<ConnectionSetup> {
    if !args.is_given() {
        return Err("a Custom connection reads its exports with a saved mapping; supply --template ID or --mapping FILE".into());
    }
    let mapping = template::mapping_text(args)?;
    decode_statement_mapping(mapping.as_bytes()).map_err(|error| {
        super::import_error(clams_engine::CustomImportError::Mapping(error), &mapping)
    })?;
    Ok(ConnectionSetup::Custom(CustomConnectionConfiguration {
        mapping,
    }))
}

#[doc = r" `error`, naming the `asset add` command that registers a missing stablecoin quote."]
pub(in crate::connection) fn setup_error(
    error: ConnectionSetupError,
) -> Box<dyn std::error::Error> {
    let ConnectionSetupError::QuoteAsset { code, precision } = &error else {
        return error.into();
    };
    format!("{error}: clams asset add --code {code} --label {code} --class stablecoin --unit {code} --precision {precision}; a fiat currency the rates service does not support takes --class fiat").into()
}

#[doc = r" The saved mapping of the Custom connection `connection`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a connection of another kind or one without a saved mapping."]
pub(super) fn saved(
    read: &clams_engine::EngineRead<'_>,
    connection: ConnectionId,
) -> CliResult<Option<String>> {
    let Some(descriptor) = read.connection_descriptor(connection)? else {
        return Err(format!("connection {connection} does not exist").into());
    };
    if descriptor.connection.kind != ConnectionKind::Custom {
        return Ok(None);
    }
    match descriptor
        .configuration
        .and_then(|record| record.configuration.settings)
    {
        Some(ConnectionSettings::Custom(settings)) => Ok(Some(settings.mapping)),
        _ => Err(format!("Custom connection {connection} has no saved mapping; save one with clams connection update {connection} --mapping FILE").into()),
    }
}

#[doc = r" Describes the configured Custom connection `connection` and its mapping's format."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error when its status or saved mapping cannot be read."]
pub(in crate::connection) fn configured(
    engine: &LocalEngine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let status = configure::read_configured_status(engine, connection, ConnectionKind::Custom)?;
    let mapping = saved(&engine.read()?, connection)?.unwrap_or_default();
    let format = decode_statement_mapping(mapping.as_bytes())
        .as_ref()
        .map(StatementMapping::format)
        .map_err(|error| format!("saved Custom mapping does not decode: {error}"))?;
    Ok(Configured {
        message: format!(
            "Saved the {format} mapping for Custom connection {connection}\nImport an export with clams connection import {connection} FILE"
        ),
        status: configure::configured_status_json(&status),
        extras: vec![("mapping_format", json!(format))],
    })
}

#[doc = r" Replaces the saved mapping (and optional label) of the Custom connection `connection`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects flags Custom connections do not accept and a rejected mapping; nothing is"]
#[doc = r" written on error."]
pub(in crate::connection) fn update(
    mut engine: LocalEngine,
    connection: ConnectionId,
    label: &str,
    args: &UpdateArgs,
) -> CliResult<Output> {
    if args.config.is_some()
        || args.pairing_file.is_some()
        || args.endpoint.is_some()
        || !args.options.is_empty()
    {
        return Err("custom connections are updated from their mapping; supply --mapping FILE or --template ID".into());
    }
    crate::connection::credential_files::check(&args.credentials, ConnectionKind::Custom)?;
    let setup = setup(&args.mapping)?;
    let credentials = ConnectionCredentials::default();
    if args.dry_run {
        let root_revision = engine
            .preview_connection_configuration(connection, Some(&setup), &credentials)
            .map_err(setup_error)?;
        return configure::render_update(
            connection,
            label,
            root_revision,
            WriteStatus::DryRun { would_change: true },
            Configured {
                message: format!(
                    "Dry run: proposed mapping update for custom connection {connection} is valid; nothing was written"
                ),
                status: Value::Null,
                extras: Vec::new(),
            },
        );
    }
    let mut root_revision = engine
        .configure_connection(connection, Some(&setup), &credentials)
        .map_err(setup_error)?;
    if let Some(new_label) = args.label.as_deref()
        && engine.rename_connection(connection, new_label)?
    {
        root_revision = engine.read()?.root_info()?.data_revision;
    }
    configure::render_update(
        connection,
        label,
        root_revision,
        WriteStatus::Applied,
        configured(&engine, connection)?,
    )
}
