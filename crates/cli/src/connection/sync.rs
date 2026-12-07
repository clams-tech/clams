#![doc = r" Connection sync: facade, stored-kind dispatch, family flows and rendering."]

pub(super) mod archive;
pub(super) mod auto_process;
pub(super) mod facade;
pub(super) mod family;
mod flags;
pub(super) mod flow;
mod full;
pub(super) mod native;
mod next;
mod plugin;
pub(super) mod render;
mod source_label;

pub(super) use facade::FamilySyncResult;

use clams_engine::CancellationToken;
use clams_engine::api::{ConnectionKind, catalogue::ConnectionSettings};

use crate::{
    args::connection::sync::SyncArgs,
    storage::{CliResult, Output},
};

pub(super) fn run(args: &SyncArgs, cancellation: &CancellationToken) -> CliResult<Output> {
    if let Some(dry_run) = full::preflight(args)? {
        return Ok(dry_run);
    }
    let Some(selector) = args.connection.as_deref() else {
        return facade::run_all(args, cancellation);
    };
    let result = match facade::run_one(args, selector, cancellation)? {
        Ok(result) => result,
        Err(failed) => return Ok(failed),
    };
    let kind = result.row.kind;
    let rendered = match kind {
        ConnectionKind::CoreLn => flow::render_family("Core Lightning", &result),
        ConnectionKind::Lnd => flow::render_family("LND", &result),
        ConnectionKind::Address => flow::render_family("Address", &result),
        ConnectionKind::LiquidDescriptor => flow::render_family("Liquid descriptor", &result),
        ConnectionKind::XPub | ConnectionKind::Descriptor => {
            flow::render_family(kind.as_str(), &result)
        }
        ConnectionKind::Nwc => native::render(&result, native::NWC),
        ConnectionKind::Phoenixd => native::render(&result, native::PHOENIXD),
        ConnectionKind::Phoenix | ConnectionKind::Custom | ConnectionKind::River => {
            Err(flags::import_only(kind))
        }
        ConnectionKind::Plugin => plugin::render(&result),
        _ => Err(flags::import_only(kind)),
    };
    let rendered = rendered.map_err(|failure| {
        let failure = source_label::name_source(
            failure,
            result.row.error_code,
            result.source_label.as_deref(),
        );
        name_configure(
            failure,
            result.row.connection_id,
            result.configure_flag,
            result.row.error_code,
        )
    });
    let mut output = full::annotate(args.full, &result.row, rendered)?;
    if let Some(journals) = result.journals.as_ref() {
        auto_process::apply_to_output(&mut output, journals);
    }
    Ok(output)
}

#[doc = r" The configure flag that saves the credentials `descriptor`'s saved settings need, or"]
#[doc = r" `None` when the connection is unconfigured or has no credentials."]
fn configure_flag(
    descriptor: &clams_engine::connections::ConnectionDescriptor,
) -> Option<&'static str> {
    use super::credential_files::{flag_name, lnd_auth};
    use clams_engine::connections::CredentialFile;
    let settings = descriptor
        .configuration
        .as_ref()?
        .configuration
        .settings
        .as_ref()?;
    match settings {
        ConnectionSettings::CoreLn(_) => Some(flag_name(CredentialFile::Rune)),
        ConnectionSettings::Lnd(settings) => Some(flag_name(lnd_auth(settings.transport))),
        ConnectionSettings::Phoenixd(_) => Some(flag_name(CredentialFile::Password)),
        ConnectionSettings::Nwc(_) => Some("--pairing-file"),
        ConnectionSettings::LiquidDescriptor(_) => Some("--config"),
        ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::Plugin(_)
        | ConnectionSettings::Custom(_)
        | _ => None,
    }
}

#[doc = r" `failure` naming the `needed` configure flag that saves credentials, when the sync of"]
#[doc = r" `connection` failed for want of saved ones."]
fn name_configure(
    failure: Box<dyn std::error::Error>,
    connection: clams_ledger::ConnectionId,
    needed: Option<&str>,
    error: Option<clams_engine::connections::ConnectionSyncError>,
) -> Box<dyn std::error::Error> {
    let Some(needed) = needed else {
        return failure;
    };
    if error != Some(clams_engine::connections::ConnectionSyncError::RuntimeAccessRequired) {
        return failure;
    }
    crate::failure::context(format!(
        "connection {connection} has no saved credentials; save them with `clams connection update {connection} {needed} FILE`"
    ))(failure)
}
