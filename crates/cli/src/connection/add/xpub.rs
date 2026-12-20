#![doc = "Expands a single-signature account key into the standard receive and change scan settings."]

use bitcoin::Network;
use clams_engine::api::catalogue::{
    BitcoinXpubConnectionConfiguration, MAX_WALLET_DEFINITION_BYTES, OnchainChain,
    WalletDiscoveryPolicy, WalletDiscoveryTarget, XpubWalletDefinition, XpubWildcard,
};
use clams_engine::{Engine, connections::ConnectionSetup};
use serde_json::{Value, json};
use std::fmt::Write as _;

use crate::{args::connection::add::XpubArgs, connection::config_file, storage::CliResult};

pub(super) fn setup(engine: &Engine, args: XpubArgs) -> CliResult<ConnectionSetup> {
    let path = args
        .xpub_file
        .ok_or("pass --xpub-file with --script-type")?;
    let raw = config_file::read_text(&path, "Bitcoin xpub", MAX_WALLET_DEFINITION_BYTES)?;
    let key = raw.trim();
    if key.is_empty() || key.lines().count() != 1 {
        return Err("Bitcoin xpub file must contain one extended public key on one line".into());
    }
    let key = key.to_owned();
    let network = match args.network.map(Into::into) {
        Some(network) => network,
        None if key.starts_with("xpub") => Network::Bitcoin,
        None if key.starts_with("tpub") => return Err("a tpub can represent several networks; pass --network testnet, testnet4, signet or regtest".into()),
        None => return Err("invalid xpub; provide an account extended public key beginning with xpub or tpub".into()),
    };
    if args.script_type.is_empty() {
        return Err("pass at least one --script-type with --xpub-file".into());
    }
    let mut script_types = Vec::with_capacity(args.script_type.len());
    for selected in args.script_type {
        if script_types.contains(&selected) {
            return Err(format!(
                "duplicate --script-type '{}'; pass each script type at most once",
                selected.cli_name()
            )
            .into());
        }
        script_types.push(selected);
    }
    let source_id = crate::connection::config_file::source_flag(
        engine,
        args.source.as_deref(),
        OnchainChain::Bitcoin,
    )?;
    let mut definitions = Vec::with_capacity(script_types.len().saturating_mul(2));
    for selected in script_types {
        let script_type = selected.into();
        for suffix in ["m/0", "m/1"] {
            definitions.push(XpubWalletDefinition {
                xpub: key.clone(),
                origin: None,
                suffix: suffix.to_owned(),
                script_type,
                wildcard: XpubWildcard::Unhardened,
                target: WalletDiscoveryTarget {
                    start: 0,
                    end: super::bitcoin::UNHARDENED_END,
                    policy: WalletDiscoveryPolicy::GapLimited {
                        gap_limit: super::bitcoin::DEFAULT_GAP,
                    },
                },
            });
        }
    }
    Ok(ConnectionSetup::XPub(BitcoinXpubConnectionConfiguration {
        network,
        definitions,
        source_id,
    }))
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
