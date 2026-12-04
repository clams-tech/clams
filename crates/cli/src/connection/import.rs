#![doc = r" Dispatch of connection import on the stored connection kind."]

use clams_engine::PhoenixStatementProducer;
use clams_engine::api::ConnectionKind;

use super::{core_ln, custom, lnd, phoenix, river, selector};

pub(super) mod node_output;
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
        | ConnectionKind::LiquidDescriptor => {
            reject_node_flags(args, kind)?;
            custom::import(args)
        }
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
        ConnectionKind::Lnd => {
            reject_unused_for_node(args, kind, false)?;
            reject_directory(&args.input, kind)?;
            lnd::import(args)
        }
        ConnectionKind::CoreLn => {
            reject_unused_for_node(args, kind, true)?;
            reject_directory(&args.input, kind)?;
            core_ln::import(args)
        }
        ConnectionKind::Nwc | ConnectionKind::Plugin => Err(format!(
            "{0} connections read history from their provider with connection sync; connection import reads exports into custom, river, phoenix, phoenixd, lnd, core-ln and wallet connections",
            kind.as_str()
        )
        .into()),
        _ => Err(format!(
            "{0} connections do not support connection import",
            kind.as_str()
        )
        .into()),
    }
}

#[doc = r" Rejects node-only import flags (`--dataset`, `--source`) on non-node connections."]
fn reject_node_flags(args: &ImportArgs, kind: ConnectionKind) -> CliResult<()> {
    reject_first(
        &[
            ("--dataset", args.dataset.is_some()),
            ("--source", args.source.is_some()),
        ],
        kind,
    )
}

#[doc = r" Rejects statement-only flags on LND and Core Lightning raw JSON imports."]
fn reject_unused_for_node(
    args: &ImportArgs,
    kind: ConnectionKind,
    reject_hydrate: bool,
) -> CliResult<()> {
    reject_first(
        &[
            ("--mapping", args.mapping.mapping.is_some()),
            ("--template", args.mapping.template.is_some()),
            ("--liquid-genesis", args.liquid_genesis.is_some()),
            ("--correction", !args.corrections.is_empty()),
            ("--hydrate", reject_hydrate && args.hydrate),
            ("--source", reject_hydrate && args.source.is_some()),
        ],
        kind,
    )
}

#[doc = r" Whether a statement kind takes `--network` on its first import."]
#[derive(Clone, Copy)]
enum Network {
    Fixed,
    FirstImport,
}

#[doc = r" Rejects the mapping, node and wallet flags a fixed-format statement kind does not read."]
fn reject_unused(args: &ImportArgs, kind: ConnectionKind, network: Network) -> CliResult<()> {
    reject_first(
        &[
            ("--dataset", args.dataset.is_some()),
            ("--source", args.source.is_some()),
            ("--mapping", args.mapping.mapping.is_some()),
            ("--template", args.mapping.template.is_some()),
            ("--dry-run", args.confirm.dry_run),
            ("--hydrate", args.hydrate),
            ("--liquid-genesis", args.liquid_genesis.is_some()),
            (
                "--network",
                matches!(network, Network::Fixed) && args.network.is_some(),
            ),
        ],
        kind,
    )
}

fn reject_first(given: &[(&str, bool)], kind: ConnectionKind) -> CliResult<()> {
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
