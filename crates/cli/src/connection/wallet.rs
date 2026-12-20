#![doc = r" Xpub and descriptor wallet connection update and status."]

use std::path::Path;

use bitcoin::Network;
use clams_engine::api::{
    ConnectionKind,
    catalogue::{
        BitcoinXpubConnectionConfiguration, ConnectionSettings, OnchainChain,
        SuppliedDescriptorConfiguration, SuppliedXpubConfiguration, WalletScriptType,
    },
};
use clams_engine::{
    Engine,
    connections::{ConnectionDescriptor, ConnectionSetup},
};
use clams_ledger::ConnectionId;

use super::add::xpub::{branch_definitions, default_target, read_xpub_key, resolve_script_types};
use super::configure::{
    Configured, ConfiguredStatus, configured_status_json, read_configured_status,
};
use crate::args::connection::add::ScriptTypeArg;
use crate::storage::CliResult;

#[derive(Clone, Copy)]
pub(super) enum WalletKind {
    Xpub,
    Descriptor,
}

impl WalletKind {
    const fn kind(self) -> ConnectionKind {
        match self {
            Self::Xpub => ConnectionKind::XPub,
            Self::Descriptor => ConnectionKind::Descriptor,
        }
    }

    const fn label(self) -> &'static str {
        self.kind().as_str()
    }
}

pub(super) fn setup(
    kind: WalletKind,
    engine: &Engine,
    config: &std::path::Path,
) -> CliResult<ConnectionSetup> {
    Ok(match kind {
        WalletKind::Xpub => {
            let supplied: SuppliedXpubConfiguration =
                super::config_file::read(config, kind.label(), kind.label())?;
            let source_id = super::config_file::settings_source_id(
                engine,
                supplied.source_id.as_deref(),
                OnchainChain::Bitcoin,
            )?;
            ConnectionSetup::XPub(supplied.with_source(source_id))
        }
        WalletKind::Descriptor => {
            let supplied: SuppliedDescriptorConfiguration =
                super::config_file::read(config, kind.label(), kind.label())?;
            let source_id = super::config_file::settings_source_id(
                engine,
                supplied.source_id.as_deref(),
                OnchainChain::Bitcoin,
            )?;
            ConnectionSetup::Descriptor(supplied.with_source(source_id))
        }
    })
}

pub(super) fn configured(
    kind: WalletKind,
    engine: &Engine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let status = read_status(engine, connection, kind)?;
    Ok(Configured {
        message: format!(
            "Configured {} connection {} at revision {}; ready to sync",
            kind.label(),
            connection,
            status.configuration_revision.0,
        ),
        status: configured_status_json(&status),
        extras: Vec::new(),
    })
}

fn read_status(
    engine: &Engine,
    connection: ConnectionId,
    kind: WalletKind,
) -> CliResult<ConfiguredStatus> {
    read_configured_status(engine, connection, kind.kind())
}

pub(super) fn update_xpub(
    descriptor: &ConnectionDescriptor,
    script_types: &[ScriptTypeArg],
    xpub_file: Option<&Path>,
) -> CliResult<ConnectionSetup> {
    let Some(ConnectionSettings::BitcoinXpub(current)) = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref())
    else {
        return Err(
            "xpub connection has no saved settings yet; configure it with --config first".into(),
        );
    };
    let definitions = if let Some(path) = xpub_file {
        append_xpub_file(current, path, script_types)?
    } else {
        update_saved_script_types(current, script_types)?
    };
    Ok(ConnectionSetup::XPub(BitcoinXpubConnectionConfiguration {
        network: current.network,
        definitions,
        source_id: current.source_id,
    }))
}

fn append_xpub_file(
    current: &BitcoinXpubConnectionConfiguration,
    path: &Path,
    script_types: &[ScriptTypeArg],
) -> CliResult<Vec<clams_engine::api::catalogue::XpubWalletDefinition>> {
    let (key, shape) = read_xpub_key(path)?;
    let mainnet_connection = current.network == Network::Bitcoin;
    if shape.mainnet_key != mainnet_connection {
        return Err(format!(
            "extended public key does not match this connection's {} network",
            current.network
        )
        .into());
    }
    let resolved = resolve_script_types(script_types.to_vec(), shape.implied_script_type)?;
    let target = default_target();
    let mut definitions = current.definitions.clone();
    definitions.extend(branch_definitions(&key, &resolved, &target));
    Ok(definitions)
}

fn update_saved_script_types(
    current: &BitcoinXpubConnectionConfiguration,
    script_types: &[ScriptTypeArg],
) -> CliResult<Vec<clams_engine::api::catalogue::XpubWalletDefinition>> {
    let requested = resolve_script_types(script_types.to_vec(), None)?;
    require_single_stored_xpub(current)?;
    let mut definitions = Vec::new();
    let mut kept_types: Vec<WalletScriptType> = Vec::new();
    for def in &current.definitions {
        if requested.contains(&def.script_type) {
            definitions.push(def.clone());
            if !kept_types.contains(&def.script_type) {
                kept_types.push(def.script_type);
            }
        }
    }
    let template_type = current
        .definitions
        .first()
        .map(|def| def.script_type)
        .ok_or("xpub connection has no stored definitions; configure it with --config")?;
    let templates: Vec<&clams_engine::api::catalogue::XpubWalletDefinition> = current
        .definitions
        .iter()
        .filter(|def| def.script_type == template_type)
        .collect();
    for script_type in requested {
        if kept_types.contains(&script_type) {
            continue;
        }
        for template in &templates {
            let mut next = (*template).clone();
            next.script_type = script_type;
            definitions.push(next);
        }
    }
    Ok(definitions)
}

fn require_single_stored_xpub(current: &BitcoinXpubConnectionConfiguration) -> CliResult<()> {
    let Some(first) = current.definitions.first() else {
        return Err("xpub connection has no stored definitions; configure it with --config".into());
    };
    if current.definitions.iter().any(|def| def.xpub != first.xpub) {
        return Err(
            "this xpub connection watches multiple extended public keys; pass --xpub-file to add another key or --config to replace its definitions"
                .into(),
        );
    }
    Ok(())
}
