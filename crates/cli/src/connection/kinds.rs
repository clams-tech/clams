#![doc = "Presents connection-kind descriptions and settings examples without opening a book or provider."]

mod examples;

use clams_storage_sqlite::api::ConnectionKind;
use serde::Serialize;
use serde_json::{Value, json};

use crate::storage::{CliResult, Output, output};

#[derive(Serialize)]
struct KindDescription {
    kind: ConnectionKind,
    summary: &'static str,
    example_configuration: Option<Value>,
}

#[derive(Serialize)]
struct InstalledKind {
    plugin: String,
    version: String,
    origins: Vec<String>,
}

fn installed() -> CliResult<Vec<InstalledKind>> {
    Ok(
        clams_engine::plugins::installed_plugins(&crate::args::plugins_dir())?
            .iter()
            .filter(|plugin| {
                plugin.manifest().kind() == clams_engine::plugins::PluginKind::Connector
            })
            .map(|plugin| {
                let manifest = plugin.manifest();
                InstalledKind {
                    plugin: manifest.id().to_string(),
                    version: manifest.version().to_string(),
                    origins: manifest.origins().iter().map(ToString::to_string).collect(),
                }
            })
            .collect(),
    )
}

pub(super) fn run() -> CliResult<Output> {
    let kinds = ConnectionKind::ALL.map(describe);
    let plugins = installed()?;
    let message = if crate::presentation::plain() {
        plain(&kinds)?
    } else {
        human(&kinds, &plugins)?
    };
    output(
        message,
        json!({ "schema": "clams.connection-kinds.v1", "kinds": kinds, "plugins": plugins }),
    )
}

fn describe(kind: ConnectionKind) -> KindDescription {
    let (summary, example_configuration) = match kind {
        ConnectionKind::CoreLn => (
            "Core Lightning node via read-only REST or Commando RPC",
            Some(examples::core_ln()),
        ),
        ConnectionKind::Lnd => (
            "LND node via read-only REST, gRPC or Lightning Node Connect",
            Some(examples::lnd()),
        ),
        ConnectionKind::Nwc => (
            "Nostr Wallet Connect history, configured from the wallet's nostr+walletconnect:// pairing string with --pairing-file",
            None,
        ),
        ConnectionKind::XPub => (
            "Bitcoin wallet discovery from public extended keys",
            Some(examples::xpub()),
        ),
        ConnectionKind::Descriptor => (
            "Bitcoin wallet discovery from public output descriptors",
            Some(examples::descriptor()),
        ),
        ConnectionKind::Address => (
            "History for an explicit set of Bitcoin addresses",
            Some(examples::address()),
        ),
        ConnectionKind::Phoenix => ("Import Phoenix payment-history CSV files", None),
        ConnectionKind::Custom => ("Import CSV files with an explicit column mapping", None),
        ConnectionKind::River => ("Import River Account Activity CSV files", None),
        ConnectionKind::LiquidDescriptor => (
            "Liquid history and automatic unblinding from watch-only confidential descriptors",
            Some(examples::liquid_descriptor()),
        ),
        ConnectionKind::Phoenixd => (
            "Phoenixd node payments via the read-only HTTP API, or millisatoshi-exact CSV imports",
            Some(examples::phoenixd()),
        ),
        ConnectionKind::Plugin => (
            "Provider history through an installed connector plugin",
            None,
        ),
    };
    KindDescription {
        kind,
        summary,
        example_configuration,
    }
}

fn plain(kinds: &[KindDescription]) -> CliResult<String> {
    let rows = kinds
        .iter()
        .map(|kind| {
            Ok(vec![
                kind.kind.as_str().to_owned(),
                kind.summary.to_owned(),
                serde_json::to_string(&kind.example_configuration)?,
            ])
        })
        .collect::<CliResult<Vec<_>>>()?;
    Ok(crate::table::render(
        &["KIND", "SUMMARY", "EXAMPLE_CONFIGURATION"],
        &rows,
    ))
}

fn plugin_section(message: &mut String, plugins: &[InstalledKind]) {
    if plugins.is_empty() {
        message.push_str("No plugin is installed; install one with clams-cli plugin install FILE.");
        return;
    }
    message.push_str(
        "Installed plugins, each added with clams-cli connection add --kind plugin --plugin ID:",
    );
    for plugin in plugins {
        message.push_str("\n  ");
        message.push_str(&plugin.plugin);
        message.push(' ');
        message.push_str(&plugin.version);
    }
    message.push_str("\nThen authorize the connection in your browser, after fetching the license a paid plugin needs with clams-cli plugin license fetch:\n  clams-cli connection authorize --connection UUID");
}

fn human(kinds: &[KindDescription], plugins: &[InstalledKind]) -> CliResult<String> {
    use std::fmt::Write as _;

    let rows = kinds
        .iter()
        .map(|kind| vec![kind.kind.as_str().to_owned(), kind.summary.to_owned()])
        .collect::<Vec<_>>();
    let mut message = crate::table::render(&["KIND", "SUMMARY"], &rows);
    message.push_str("\n\nConfiguration examples\nReplace angle-bracket placeholders and example endpoints with your own values.\nSave an example object to FILE, then run:\n  clams-cli connection configure --connection UUID --config FILE\nCredentials are saved with the configuration; pass them to connection add --config FILE\nor connection configure --connection UUID: --rune-file (core-ln), --macaroon-file or\n--lnc-pairing-file (lnd), --password-file (phoenixd) and optionally --ca-file. Sync uses them. The NWC pairing string carries its own secret.\n");
    for kind in kinds {
        writeln!(&mut message, "\n{}:", kind.kind.as_str())?;
        match &kind.example_configuration {
            Some(configuration) => {
                message.push_str(&crate::presentation::format_json(configuration)?);
            }
            None if kind.kind == ConnectionKind::Plugin => plugin_section(&mut message, plugins),
            None if kind.kind == ConnectionKind::Nwc => message.push_str(
                "No configuration file; save the wallet's nostr+walletconnect:// pairing string to FILE, then run:\n  clams-cli connection configure --connection UUID --pairing-file FILE",
            ),
            None => write!(
                &mut message,
                "No configuration file; use `clams-cli connection import {} --help`.",
                kind.kind.as_str()
            )?,
        }
        message.push('\n');
    }
    Ok(message)
}
