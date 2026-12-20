#![doc = "Expands a single-signature account key into the standard receive and change scan settings."]

use bitcoin::Network;
use clams_engine::api::catalogue::{
    BitcoinXpubConnectionConfiguration, MAX_WALLET_DEFINITION_BYTES, OnchainChain,
    WalletDiscoveryPolicy, WalletDiscoveryTarget, WalletScriptType, XpubWalletDefinition,
    XpubWildcard,
};
use clams_engine::{
    Engine,
    connections::{ConnectionSetup, inspect_bitcoin_xpub},
};
use serde_json::{Value, json};
use std::fmt::Write as _;

use crate::{
    args::connection::add::{ScriptTypeArg, XpubArgs},
    connection::config_file,
    storage::CliResult,
};

pub(super) fn setup(engine: &Engine, args: XpubArgs) -> CliResult<ConnectionSetup> {
    let path = args
        .xpub_file
        .ok_or("pass --xpub-file with an account extended public key")?;
    let (key, shape) = read_xpub_key(&path)?;
    let network = match args.network.map(Into::into) {
        Some(network) => network,
        None if shape.mainnet_key => Network::Bitcoin,
        None => {
            return Err(
                "a test-network extended public key can represent several networks; pass --network testnet, testnet4, signet or regtest"
                    .into(),
            );
        }
    };
    let script_types = resolve_script_types(args.script_type, shape.implied_script_type)?;
    let source_id = crate::connection::config_file::source_flag(
        engine,
        args.source.as_deref(),
        OnchainChain::Bitcoin,
    )?;
    let target = default_target();
    let definitions = branch_definitions(&key, &script_types, &target);
    Ok(ConnectionSetup::XPub(BitcoinXpubConnectionConfiguration {
        network,
        definitions,
        source_id,
    }))
}

pub(in crate::connection) fn read_xpub_key(
    path: &std::path::Path,
) -> CliResult<(String, clams_engine::connections::BitcoinXpubShape)> {
    let raw = config_file::read_text(path, "Bitcoin xpub", MAX_WALLET_DEFINITION_BYTES)?;
    let key = raw.trim();
    if key.is_empty() || key.lines().count() != 1 {
        return Err("Bitcoin xpub file must contain one extended public key on one line".into());
    }
    let shape = inspect_bitcoin_xpub(key)?;
    Ok((key.to_owned(), shape))
}

pub(in crate::connection) const fn default_target() -> WalletDiscoveryTarget {
    WalletDiscoveryTarget {
        start: 0,
        end: super::bitcoin::UNHARDENED_END,
        policy: WalletDiscoveryPolicy::GapLimited {
            gap_limit: super::bitcoin::DEFAULT_GAP,
        },
    }
}

pub(in crate::connection) fn branch_definitions(
    key: &str,
    script_types: &[WalletScriptType],
    target: &WalletDiscoveryTarget,
) -> Vec<XpubWalletDefinition> {
    let mut definitions = Vec::with_capacity(script_types.len().saturating_mul(2));
    for &script_type in script_types {
        for suffix in ["m/0", "m/1"] {
            definitions.push(XpubWalletDefinition {
                xpub: key.to_owned(),
                origin: None,
                suffix: suffix.to_owned(),
                script_type,
                wildcard: XpubWildcard::Unhardened,
                target: target.clone(),
            });
        }
    }
    definitions
}

pub(in crate::connection) fn resolve_script_types(
    selected: Vec<ScriptTypeArg>,
    implied: Option<WalletScriptType>,
) -> CliResult<Vec<WalletScriptType>> {
    if selected.is_empty() {
        let script_type = implied.ok_or(
            "pass at least one --script-type with --xpub-file (only ypub/upub and zpub/vpub imply a script type)",
        )?;
        return Ok(vec![script_type]);
    }
    let mut unique = Vec::with_capacity(selected.len());
    for entry in selected {
        if unique.contains(&entry) {
            return Err(format!(
                "duplicate --script-type '{}'; pass each script type at most once",
                entry.cli_name()
            )
            .into());
        }
        unique.push(entry);
    }
    Ok(unique.into_iter().map(Into::into).collect())
}

pub(super) fn describe(
    settings: &BitcoinXpubConnectionConfiguration,
    message: &mut String,
) -> CliResult<Value> {
    writeln!(
        message,
        "\nNetwork: {}\nSource: {}",
        settings.network, settings.source_id
    )?;
    let mut members = Vec::with_capacity(settings.definitions.len());
    for definition in &settings.definitions {
        let target = &definition.target;
        let suffix = &definition.suffix;
        let script_type = definition.script_type.as_str();
        let wildcard = definition.wildcard.as_str();
        write!(message, "{suffix} ({script_type}, {wildcard}), ")?;
        super::bitcoin::write_target(message, target)?;
        members.push(json!({ "suffix": suffix, "script_type": script_type, "wildcard": wildcard, "target": target }));
    }
    Ok(
        json!({ "source_id": settings.source_id.to_string(), "network": settings.network, "members": members }),
    )
}
