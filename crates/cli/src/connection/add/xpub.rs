#![doc = "Expands a single-signature account key into the standard receive and change scan settings."]

use bitcoin::Network;
use clams_engine::{LocalEngine, connections::ConnectionSetup};
use clams_storage_sqlite::api::catalogue::{
    BitcoinXpubConnectionConfiguration, OnchainChain, WalletDiscoveryPolicy, WalletDiscoveryTarget,
    XpubWalletDefinition, XpubWildcard,
};
use serde_json::{Value, json};
use std::fmt::Write as _;

use crate::{
    args::connection::add::XpubArgs, connection::config_file, failure::context, storage::CliResult,
};

pub(super) fn setup(engine: &LocalEngine, args: XpubArgs) -> CliResult<ConnectionSetup> {
    let key = args.xpub.ok_or("pass --xpub with --script-type")?;
    let network = match args.network {
        Some(network) => network,
        None if key.starts_with("xpub") => Network::Bitcoin,
        None if key.starts_with("tpub") => return Err("a tpub can represent several networks; pass --network testnet, testnet4, signet or regtest".into()),
        None => return Err("invalid --xpub; provide an account extended public key beginning with xpub or tpub".into()),
    };
    let script_type = args.script_type.ok_or("pass --script-type with --xpub")?;
    let source_id =
        config_file::settings_source_id(engine, args.source.as_deref(), OnchainChain::Bitcoin)
        .map_err(context("could not select the account's Bitcoin source; run clams-cli onchain list and pass --source UUID, or register a source with clams-cli onchain add"))?;
    let definitions = ["m/0", "m/1"]
        .map(|suffix| XpubWalletDefinition {
            xpub: key.clone(),
            origin: None,
            suffix: suffix.to_owned(),
            script_type,
            wildcard: XpubWildcard::Unhardened,
            target: WalletDiscoveryTarget {
                start: 0,
                end: 1 << 31,
                policy: WalletDiscoveryPolicy::GapLimited { gap_limit: 20 },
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
        write!(
            message,
            "{suffix} ({script_type}, {wildcard}), indexes {}..{}",
            target.start, target.end
        )?;
        match target.policy {
            WalletDiscoveryPolicy::Finite => writeln!(message, " (exclusive end)")?,
            WalletDiscoveryPolicy::GapLimited { gap_limit } => {
                writeln!(message, " (exclusive end), gap {gap_limit}")?;
            }
        }
        members.push(json!({ "suffix": suffix, "script_type": script_type, "wildcard": wildcard, "target": target }));
    }
    Ok(
        json!({ "source_id": settings.source_id.to_string(), "network": settings.network, "members": members }),
    )
}
