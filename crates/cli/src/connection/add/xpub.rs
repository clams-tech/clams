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
    let script_type = args
        .script_type
        .map(Into::into)
        .ok_or("pass --script-type with --xpub-file")?;
    let source_id = crate::connection::config_file::source_flag(
        engine,
        args.source.as_deref(),
        OnchainChain::Bitcoin,
    )?;
    let definitions = ["m/0", "m/1"]
        .map(|suffix| XpubWalletDefinition {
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
        })
        .into();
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
