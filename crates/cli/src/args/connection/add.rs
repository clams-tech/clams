#![doc = "Per-kind registration arguments for offline, atomic connection creation."]

use super::{Args, PathBuf, Subcommand};
use clams_storage_sqlite::api::catalogue::WalletScriptType;

#[derive(Args)]
pub(crate) struct Named {
    #[doc = "Local display label, unique among live connections."]
    #[arg(long)]
    pub label: String,
}

#[derive(Args)]
pub(crate) struct FileArgs {
    #[command(flatten)]
    pub name: Named,
    #[doc = "JSON settings file, at most 64 KiB. Run clams-cli config connection add KIND for fields and examples."]
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
}

#[derive(Args)]
pub(crate) struct XpubArgs {
    #[doc = "Single-signature account xpub or tpub. Supply --script-type. Derives the receive and change branches. Use --config for other paths, gaps or multiple script types."]
    #[arg(
        long,
        requires = "script_type",
        conflicts_with = "config",
        value_name = "KEY"
    )]
    pub xpub: Option<String>,
    #[doc = "Required with --xpub. Choose `pkh` for legacy, `sh_wpkh` for wrapped segwit, `wpkh` for native segwit or `tr` for Taproot."]
    #[arg(long, requires = "xpub", value_parser = script_types())]
    pub script_type: Option<WalletScriptType>,
    #[doc = "Bitcoin network for --xpub. Mainnet keys select bitcoin automatically; tpub requires testnet, testnet4, signet or regtest."]
    #[arg(long, requires = "xpub")]
    pub network: Option<bitcoin::Network>,
    #[doc = "Bitcoin source UUID for --xpub, from onchain list. Omit when the book has one Bitcoin source."]
    #[arg(long, requires = "xpub", value_name = "UUID")]
    pub source: Option<String>,
}

fn script_types() -> impl clap::builder::TypedValueParser<Value = WalletScriptType> {
    use WalletScriptType::{Pkh, ShWpkh, Tr, Wpkh};
    use clap::builder::{PossibleValuesParser, TypedValueParser as _};
    let choices = [Pkh, ShWpkh, Wpkh, Tr];
    PossibleValuesParser::new(choices.map(WalletScriptType::as_str)).try_map(move |name: String| {
        choices
            .into_iter()
            .find(|choice| choice.as_str() == name)
            .ok_or("unsupported script type")
    })
}

#[derive(Subcommand)]
pub(crate) enum AddKind {
    #[doc = "Core Lightning node via REST or Commando."]
    #[command(
        after_help = "Run clams-cli config connection add core-ln for settings fields and a JSON example."
    )]
    CoreLn {
        #[command(flatten)]
        file: FileArgs,
        #[doc = "File containing the node's read-only rune for the chosen sync profile."]
        #[arg(long, requires = "config", value_name = "FILE")]
        rune_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private REST endpoint."]
        #[arg(long, requires = "config", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "LND node via REST, gRPC or Lightning Node Connect."]
    #[command(
        after_help = "Run clams-cli config connection add lnd for settings fields and a JSON example."
    )]
    Lnd {
        #[command(flatten)]
        file: FileArgs,
        #[doc = "Read-only macaroon for REST or gRPC."]
        #[arg(
            long,
            requires = "config",
            conflicts_with = "lnc_pairing_file",
            value_name = "FILE"
        )]
        macaroon_file: Option<PathBuf>,
        #[doc = "Lightning Node Connect pairing JSON for the LNC transport."]
        #[arg(long, requires = "config", value_name = "FILE")]
        lnc_pairing_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private TLS endpoint."]
        #[arg(long, requires = "config", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "Phoenixd node via its read-only HTTP API or payment-history CSV imports."]
    #[command(
        after_help = "Run clams-cli config connection add phoenixd for settings fields and a JSON example."
    )]
    Phoenixd {
        #[command(flatten)]
        file: FileArgs,
        #[doc = "File containing Phoenixd's limited-access password."]
        #[arg(long, requires = "config", value_name = "FILE")]
        password_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private HTTPS endpoint."]
        #[arg(long, requires = "config", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "Nostr Wallet Connect history from the wallet's pairing string."]
    Nwc {
        #[command(flatten)]
        name: Named,
        #[doc = "File containing the wallet's nostr+walletconnect:// pairing string. Omit to configure later."]
        #[arg(long, value_name = "FILE")]
        pairing_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private relay."]
        #[arg(long, requires = "pairing_file", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "Bitcoin wallet from an extended public key."]
    #[command(
        after_help = "Example:\n  clams-cli connection add xpub --label Savings --xpub '<account-xpub>' --script-type wpkh\n\nThe account shortcut starts at index 0 on receive (m/0) and change (m/1), with a discovery gap of 20 consecutive unused addresses per branch. Run clams-cli config connection add xpub for custom paths, script types and scan ranges. After registration, run clams-cli connection sync --connection Savings."
    )]
    Xpub {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        account: XpubArgs,
    },
    #[doc = "Bitcoin wallet from public output descriptors."]
    #[command(
        after_help = "Run clams-cli config connection add descriptor for settings fields and a JSON example."
    )]
    Descriptor(FileArgs),
    #[doc = "Bitcoin history for a fixed set of addresses."]
    #[command(
        after_help = "Run clams-cli config connection add address for settings fields and a JSON example."
    )]
    Address(FileArgs),
    #[doc = "Liquid wallet from watch-only confidential descriptors."]
    #[command(
        after_help = "Run clams-cli config connection add liquid-descriptor for settings fields and a JSON example."
    )]
    LiquidDescriptor(FileArgs),
    #[doc = "Import Phoenix payment-history CSV files with connection import phoenix."]
    Phoenix(Named),
    #[doc = "Import mapped CSV files with connection import custom."]
    Custom(Named),
    #[doc = "Import River Account Activity CSV files with connection import river."]
    River(Named),
    #[doc = "Provider history through an installed connector plugin."]
    Plugin {
        #[command(flatten)]
        name: Named,
        #[doc = "Installed connector plugin ID from plugin list. After adding, run connection authorize."]
        #[arg(long, value_name = "ID")]
        plugin: String,
    },
}
