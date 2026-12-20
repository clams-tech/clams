#![doc = "Direct `--endpoint` update helper and credential-retention reporting for node connections."]

use clams_engine::{
    Engine,
    api::{ConnectionKind, catalogue::ConnectionSettings},
    connections::{ConnectionDescriptor, ConnectionSetup},
};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use crate::{
    args::connection::update::UpdateArgs,
    connection::not_accepted,
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

#[doc = "Builds a `ConnectionSetup` replacing only the saved endpoint for `CoreLn`, LND or Phoenixd."]
pub(super) fn replace_endpoint(
    descriptor: &ConnectionDescriptor,
    endpoint: &str,
) -> CliResult<ConnectionSetup> {
    let settings = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref())
        .ok_or("connection has no saved settings yet; configure it with --config first")?;
    match settings {
        ConnectionSettings::CoreLn(current) => {
            let mut next = current.clone();
            endpoint.clone_into(&mut next.endpoint);
            Ok(ConnectionSetup::CoreLn(next))
        }
        ConnectionSettings::Lnd(current) => {
            let mut next = current.clone();
            endpoint.clone_into(&mut next.endpoint);
            Ok(ConnectionSetup::Lnd(next))
        }
        ConnectionSettings::Phoenixd(current) => {
            let mut next = current.clone();
            endpoint.clone_into(&mut next.endpoint);
            Ok(ConnectionSetup::Phoenixd(*next))
        }
        ConnectionSettings::Nwc(_)
        | ConnectionSettings::LiquidDescriptor(_)
        | ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::Custom(_)
        | ConnectionSettings::Plugin(_)
        | _ => Err(format!(
            "--endpoint is only supported for core-ln, lnd, phoenixd and plugin connections (not {})",
            descriptor.connection.kind.as_str()
        )
        .into()),
    }
}

#[doc = "Returns whether `connection` currently has saved credentials stored."]
pub(super) fn has_saved_credentials(
    engine: &Engine,
    connection: ConnectionId,
    kind: ConnectionKind,
) -> CliResult<bool> {
    let presence = engine
        .read()?
        .connection_material_presence(connection, kind)?;
    Ok(presence.credential_saved.unwrap_or(false))
}

#[doc = "Returns the credential update `next_command` when credentials were cleared on update."]
pub(super) fn credential_next_command(kind: ConnectionKind, label: &str) -> String {
    let quoted = format!("\"{}\"", label.replace('"', "\\\""));
    let flag = match kind {
        ConnectionKind::CoreLn => "--rune-file FILE",
        ConnectionKind::Lnd => "--macaroon-file FILE",
        ConnectionKind::Phoenixd => "--password-file FILE",
        ConnectionKind::Nwc => "--pairing-file FILE",
        ConnectionKind::LiquidDescriptor
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::Address
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::Plugin
        | _ => "--config FILE",
    };
    format!("clams connection update {quoted} {flag}")
}

#[doc = "Rejects kind-specific update flags that do not apply to `kind`."]
pub(super) fn reject_kind_only_flags(kind: ConnectionKind, args: &UpdateArgs) -> CliResult<()> {
    if args.mapping.is_given() && kind != ConnectionKind::Custom {
        let flag = if args.mapping.mapping.is_some() {
            "--mapping"
        } else {
            "--template"
        };
        return Err(not_accepted(flag, &[ConnectionKind::Custom], kind));
    }
    if !args.options.is_empty() && kind != ConnectionKind::Plugin {
        return Err(not_accepted("--option", &[ConnectionKind::Plugin], kind));
    }
    if args.endpoint.is_some()
        && !matches!(
            kind,
            ConnectionKind::CoreLn
                | ConnectionKind::Lnd
                | ConnectionKind::Phoenixd
                | ConnectionKind::Plugin
        )
    {
        return Err(not_accepted(
            "--endpoint",
            &[
                ConnectionKind::CoreLn,
                ConnectionKind::Lnd,
                ConnectionKind::Phoenixd,
                ConnectionKind::Plugin,
            ],
            kind,
        ));
    }
    if args.policy_asset.is_some() && kind != ConnectionKind::LiquidDescriptor {
        return Err(not_accepted(
            "--policy-asset",
            &[ConnectionKind::LiquidDescriptor],
            kind,
        ));
    }
    if !args.script_type.is_empty() && kind != ConnectionKind::XPub {
        return Err(not_accepted("--script-type", &[ConnectionKind::XPub], kind));
    }
    if args.xpub_file.is_some() && kind != ConnectionKind::XPub {
        return Err(not_accepted("--xpub-file", &[ConnectionKind::XPub], kind));
    }
    Ok(())
}

#[doc = "Renames a connection when no configuration or credential flags are supplied."]
pub(super) fn update_label_only(
    engine: &mut Engine,
    connection: ConnectionId,
    args: &UpdateArgs,
) -> CliResult<Output> {
    let label = args
        .label
        .as_deref()
        .ok_or("supply at least one update flag")?;
    let (status, message) = if args.dry_run {
        let changed = engine.preview_rename_connection(connection, label)?;
        let msg = if changed {
            format!("Dry run: would update connection {connection} label to {label}")
        } else {
            format!("Dry run: connection {connection} already has label {label}")
        };
        (
            WriteStatus::DryRun {
                would_change: changed,
            },
            msg,
        )
    } else {
        let changed = engine.rename_connection(connection, label)?;
        let msg = if changed {
            format!("Updated connection {connection} label to {label}")
        } else {
            format!("Connection {connection} already has label {label}")
        };
        (WriteStatus::committed(changed), msg)
    };
    let rev = engine.read()?.root_info()?.data_revision;
    record_output(
        message,
        status.with(json!({
            "schema": "clams.connection-update.v1",
            "connection_id": connection.to_string(),
            "label": label,
            "root_revision": rev.0,
            "configuration": Value::Null,
            "next_command": Value::Null,
        })),
    )
}
