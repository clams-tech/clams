#![doc = r" Dispatch of connection import on the stored connection kind."]

use clams_engine::PhoenixStatementProducer;
use clams_storage_sqlite::api::ConnectionKind;

use super::{custom, phoenix, river, selector};

mod retry;
use crate::{
    args::connection::import::ImportArgs,
    storage::{CliResult, Output},
};

pub(super) fn run(args: &ImportArgs) -> CliResult<Output> {
    let (connection, kind) = {
        let engine = crate::book::open()?;
        let connection = selector::resolve_connection(&engine, &args.connection)?;
        let kind = super::configure::require_connection(&engine, connection)?
            .connection
            .kind;
        (connection, kind)
    };
    let mut output = dispatch(args, kind)?;
    if !crate::presentation::plain()
        && let Some(retry) = retry::command(&output.value, connection, &args.input)
    {
        output.message.push_str(&retry);
    }
    Ok(output)
}

fn dispatch(args: &ImportArgs, kind: ConnectionKind) -> CliResult<Output> {
    match kind {
        ConnectionKind::Custom
        | ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor => custom::import(args),
        ConnectionKind::River => {
            reject_unused(args, kind, Network::Fixed)?;
            reject_directory(&args.input, kind)?;
            river::import(args)
        }
        ConnectionKind::Phoenix => {
            reject_unused(args, kind, Network::FirstImport)?;
            reject_directory(&args.input, kind)?;
            phoenix::import(PhoenixStatementProducer::Phoenix, args)
        }
        ConnectionKind::Phoenixd => {
            reject_unused(args, kind, Network::FirstImport)?;
            reject_directory(&args.input, kind)?;
            phoenix::import(PhoenixStatementProducer::Phoenixd, args)
        }
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::Plugin => Err(format!(
            "{0} connections read history from their provider with connection sync; connection import reads exports into custom, river, phoenix, phoenixd and wallet connections",
            kind.as_str()
        )
        .into()),
    }
}

#[doc = r" Whether a statement kind takes `--network` on its first import."]
#[derive(Clone, Copy)]
enum Network {
    Fixed,
    FirstImport,
}

#[doc = r" Rejects the mapping and wallet flags a fixed-format statement kind does not read."]
fn reject_unused(args: &ImportArgs, kind: ConnectionKind, network: Network) -> CliResult<()> {
    let given = [
        ("--mapping", args.mapping.mapping.is_some()),
        ("--template", args.mapping.template.is_some()),
        ("--dry-run", args.confirm.dry_run),
        ("--hydrate", args.hydrate),
        ("--liquid-genesis", args.liquid_genesis.is_some()),
        (
            "--network",
            matches!(network, Network::Fixed) && args.network.is_some(),
        ),
    ];
    match given.iter().find(|(_, supplied)| *supplied) {
        Some((flag, _)) => Err(format!(
            "{flag} does not apply to a {} connection import; remove it",
            kind.as_str()
        )
        .into()),
        None => Ok(()),
    }
}

#[doc = r" Rejects directory paths on fixed-format statement connections."]
fn reject_directory(path: &std::path::Path, kind: ConnectionKind) -> CliResult<()> {
    if path != std::path::Path::new("-") && path.is_dir() {
        return Err(format!(
            "directory import is supported for custom imports; pass a CSV file for a {} connection",
            kind.as_str()
        )
        .into());
    }
    Ok(())
}
