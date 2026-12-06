#![doc = "Expands direct Bitcoin address and public descriptor inputs into typed connection settings."]

use super::{FileArgs, Input, Named, xpub};
use crate::{
    args::connection::add::bitcoin::{AddressArgs, DescriptorArgs},
    connection::config_file,
    storage::CliResult,
};
use bitcoin::{Address, Network, address::NetworkUnchecked};
use clams_engine::api::{
    ConnectionKind,
    catalogue::{
        AddressConnectionConfiguration, BitcoinDescriptorConnectionConfiguration,
        ConfigurationReason, DescriptorWalletDefinition, FieldProblem,
        MAX_CONNECTION_SETTINGS_BYTES, MAX_WALLET_DEFINITIONS, OnchainChain, WalletDiscoveryPolicy,
        WalletDiscoveryTarget,
    },
};
use clams_engine::{
    Engine,
    connections::{
        ConfigurationRejection, ConnectionSetup, DescriptorPaths, inspect_bitcoin_descriptor,
    },
};
use serde_json::{Value, json};
use std::{fmt::Write as _, path::Path};

pub(super) fn address_input(file: FileArgs, args: AddressArgs) -> (ConnectionKind, Named, Input) {
    let input = if args.address.is_empty() {
        Input::File(file.config)
    } else {
        Input::Addresses(args)
    };
    (ConnectionKind::Address, file.name, input)
}

pub(super) fn descriptor_input(
    file: FileArgs,
    args: DescriptorArgs,
) -> (ConnectionKind, Named, Input) {
    let input = if args.descriptor_file.is_empty() {
        Input::File(file.config)
    } else {
        Input::Descriptors(args)
    };
    (ConnectionKind::Descriptor, file.name, input)
}

pub(super) fn addresses(engine: &Engine, args: AddressArgs) -> CliResult<ConnectionSetup> {
    let network = match args.network.map(Into::into) {
        Some(network) => network,
        None => address_network(&args.address)?,
    };
    Ok(ConnectionSetup::Address(AddressConnectionConfiguration {
        network,
        addresses: args.address,
        source_id: config_file::source_flag(engine, args.source.as_deref(), OnchainChain::Bitcoin)?,
    }))
}

fn address_network(addresses: &[String]) -> CliResult<Network> {
    use Network::{Bitcoin, Regtest, Signet, Testnet, Testnet4};
    let mut candidates = vec![Bitcoin, Regtest, Signet, Testnet, Testnet4];
    for address in addresses {
        let parsed = address.parse::<Address<NetworkUnchecked>>().map_err(
            ConfigurationRejection::caused(ConfigurationReason::field(
                "--address",
                FieldProblem::Format {
                    expected: "a valid Bitcoin address",
                },
            )),
        )?;
        candidates.retain(|network| parsed.is_valid_for_network(*network));
    }
    match candidates.as_slice() {
        [only] => Ok(*only),
        [] => Err("the addresses do not share a Bitcoin network; register addresses from each network separately".into()),
        compatible => {
            let networks = compatible.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
            Err(format!("these addresses share a test-network encoding; pass --network with one of {networks}").into())
        }
    }
}

fn read_descriptor_lines(path: &Path) -> CliResult<Vec<String>> {
    let text = config_file::read_text(
        path,
        "Bitcoin descriptor export",
        MAX_CONNECTION_SETTINGS_BYTES,
    )?;
    let lines: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    if lines.is_empty() {
        return Err(
            "empty Bitcoin descriptor export; supply one public descriptor per line".into(),
        );
    }
    Ok(lines)
}

pub(super) const DEFAULT_GAP: u32 = 20;
pub(super) const UNHARDENED_END: u32 = 1 << 31;

pub(super) fn descriptors(engine: &Engine, args: DescriptorArgs) -> CliResult<ConnectionSetup> {
    let mut files = args.descriptor_file;
    if let Some(change) = args.change_descriptor_file {
        files.push(change);
    }
    if files.is_empty() {
        return Err("supply one or more public descriptors with --descriptor-file".into());
    }
    let stdin_count = files
        .iter()
        .filter(|path| path.as_path() == Path::new("-"))
        .count();
    if stdin_count > 1 {
        return Err(
            "cannot read multiple descriptor inputs from stdin (-); supply at most one input as -"
                .into(),
        );
    }
    let mut definitions = Vec::new();
    let mut mainnet_key = false;
    for path in &files {
        for descriptor in read_descriptor_lines(path)? {
            if definitions.len() >= MAX_WALLET_DEFINITIONS {
                return Err(format!(
                    "too many Bitcoin descriptor definitions; supply up to {MAX_WALLET_DEFINITIONS} across all files"
                )
                .into());
            }
            let shape = inspect_bitcoin_descriptor(&descriptor)?;
            mainnet_key |= shape.mainnet_key;
            let target = scan(shape.ranged, args.start, args.end_exclusive, args.gap_limit);
            definitions.push(DescriptorWalletDefinition { descriptor, target });
        }
    }
    let network = args.network.map(Into::into).or(mainnet_key.then_some(Network::Bitcoin)).ok_or("descriptor network is ambiguous; pass --network bitcoin, testnet, testnet4, signet or regtest")?;
    Ok(ConnectionSetup::Descriptor(
        BitcoinDescriptorConnectionConfiguration {
            network,
            definitions,
            source_id: config_file::source_flag(
                engine,
                args.source.as_deref(),
                OnchainChain::Bitcoin,
            )?,
        },
    ))
}

fn scan(
    ranged: bool,
    start: Option<u32>,
    end: Option<u32>,
    gap: Option<u32>,
) -> WalletDiscoveryTarget {
    let gap = gap.or((ranged && end.is_none()).then_some(DEFAULT_GAP));
    WalletDiscoveryTarget {
        start: start.unwrap_or(0),
        end: end.unwrap_or(if ranged { UNHARDENED_END } else { 1 }),
        policy: gap.map_or(WalletDiscoveryPolicy::Finite, |gap_limit| {
            WalletDiscoveryPolicy::GapLimited { gap_limit }
        }),
    }
}

pub(super) fn describe(setup: &ConnectionSetup, message: &mut String) -> CliResult<Option<Value>> {
    Ok(Some(match setup {
        ConnectionSetup::XPub(settings) => xpub::describe(settings, message)?,
        ConnectionSetup::Address(settings) => {
            writeln!(
                message,
                "\nNetwork: {}\nSource: {}\nAddresses supplied: {}",
                settings.network,
                settings.source_id,
                settings.addresses.len()
            )?;
            json!({"network":settings.network, "source_id":settings.source_id.to_string(), "supplied_address_count":settings.addresses.len()})
        }
        ConnectionSetup::Descriptor(settings) => describe_descriptors(settings, message)?,
        ConnectionSetup::LiquidDescriptor(settings) => super::liquid::describe(settings, message)?,
        ConnectionSetup::CoreLn(_)
        | ConnectionSetup::Lnd(_)
        | ConnectionSetup::Nwc(_)
        | ConnectionSetup::Phoenixd(_)
        | ConnectionSetup::Custom(_)
        | _ => return Ok(None),
    }))
}

fn describe_descriptors(
    settings: &BitcoinDescriptorConnectionConfiguration,
    message: &mut String,
) -> CliResult<Value> {
    writeln!(
        message,
        "\nNetwork: {}\nSource: {}\nPublic descriptor exports: {}",
        settings.network,
        settings.source_id,
        settings.definitions.len()
    )?;
    let mut definitions = Vec::new();
    for (index, definition) in settings.definitions.iter().enumerate() {
        let target = &definition.target;
        let paths = inspect_bitcoin_descriptor(&definition.descriptor)?.paths;
        let (scope, count) = match paths {
            DescriptorPaths::Receive => ("receive", 1),
            DescriptorPaths::Change => ("change", 1),
            DescriptorPaths::ReceiveChange => ("receive and change", 2),
            DescriptorPaths::Other(1) => ("single path", 1),
            DescriptorPaths::Other(count) => ("multipath", count),
            _ => ("unknown", 0),
        };
        write!(message, "Definition {index} ({scope}), ")?;
        write_target(message, target)?;
        definitions.push(json!({"target":target, "scope":scope, "path_count":count}));
        if settings.definitions.len() == 1 && paths == DescriptorPaths::Receive {
            writeln!(
                message,
                "Only the receive branch was supplied. If your wallet exports change separately, include its descriptor when configuring the connection."
            )?;
        }
    }
    Ok(
        json!({"network":settings.network, "source_id":settings.source_id.to_string(), "definitions":definitions}),
    )
}

pub(super) fn write_target(message: &mut String, target: &WalletDiscoveryTarget) -> CliResult<()> {
    write!(
        message,
        "indexes {}..{} (exclusive end)",
        target.start, target.end
    )?;
    if let WalletDiscoveryPolicy::GapLimited { gap_limit } = target.policy {
        write!(message, ", gap {gap_limit}")?;
    }
    writeln!(message)?;
    Ok(())
}
