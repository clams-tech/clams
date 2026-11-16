#![doc = r" Connection sync: facade, stored-kind dispatch, family flows and rendering."]

pub(super) mod archive;
pub(super) mod facade;
pub(super) mod family;
mod flags;
pub(super) mod flow;
mod full;
pub(super) mod native;
mod plugin;
mod render;
mod source_label;

pub(super) use facade::FamilySyncResult;

use clams_engine::CancellationToken;
use clams_storage_sqlite::api::ConnectionKind;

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
    };
    let rendered = rendered.map_err(|failure| {
        source_label::name_source(
            failure,
            result.row.error_code,
            result.source_label.as_deref(),
        )
    });
    full::annotate(args.full, &result.row, rendered)
}
