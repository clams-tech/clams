#![doc = "Per-kind registration arguments for offline, atomic connection creation."]

pub(crate) mod bitcoin;
pub(crate) mod lightning;
pub(crate) mod liquid;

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
    pub network: Option<::bitcoin::Network>,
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
        after_help = "Example:\n  clams-cli connection add core-ln --label Home --endpoint https://localhost:3010 --node-id '<id>' --rune-file rune.txt --ca-file ca.pem\n\nCopy id from lightning-cli getinfo. This registers REST settlement history offline: invoices, forwards and outgoing payments. Use a read-only rune permitting getinfo, listinvoices, listforwards and listsendpays. For Commando, additional channel history or an onchain source use --config FILE. Run clams-cli config connection add core-ln for all fields."
    )]
    CoreLn {
        #[command(flatten)]
        node: lightning::NodeArgs,
        #[doc = "HTTPS REST endpoint. Supply --node-id and --rune-file, plus --ca-file for a private CA."]
        #[arg(long, requires_all = ["node_id", "rune_file"], value_name = "URL")]
        endpoint: Option<String>,
        #[doc = "File containing the node's read-only rune for the chosen sync profile."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        rune_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private REST endpoint."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "LND node via REST, gRPC or Lightning Node Connect."]
    #[command(
        after_help = "Example:\n  clams-cli connection add lnd --label Home --endpoint https://localhost:10009 --node-id '<identity_pubkey>' --macaroon-file clams-lnd.macaroon --ca-file tls.cert\n\nCopy identity_pubkey from lncli getinfo. The endpoint shortcut registers gRPC settlement history offline. Choose --transport rest for the REST interface. Supply a read-only macaroon covering GetInfo, ListInvoices, ListPayments and ForwardingHistory. Use --config FILE for native wallet and channel history or Lightning Node Connect. Run clams-cli config connection add lnd for all fields."
    )]
    Lnd {
        #[command(flatten)]
        node: lightning::NodeArgs,
        #[doc = "LND HTTPS endpoint. Supply --node-id and --macaroon-file. gRPC requires a bare origin with an explicit port."]
        #[arg(long, requires_all = ["node_id", "macaroon_file"], value_name = "URL")]
        endpoint: Option<String>,
        #[doc = "Transport for --endpoint. Omit for gRPC. Select rest when using LND's REST port."]
        #[arg(long, value_enum, requires = "endpoint")]
        transport: Option<lightning::LndApi>,
        #[doc = "Read-only macaroon for REST or gRPC."]
        #[arg(
            long,
            requires = "node_input",
            conflicts_with = "lnc_pairing_file",
            value_name = "FILE"
        )]
        macaroon_file: Option<PathBuf>,
        #[doc = "Lightning Node Connect pairing JSON for the LNC transport."]
        #[arg(long, requires = "config", value_name = "FILE")]
        lnc_pairing_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private TLS endpoint."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "Phoenixd node via its read-only HTTP API or payment-history CSV imports."]
    #[command(
        after_help = "Example:\n  clams-cli connection add phoenixd --label Home --endpoint http://127.0.0.1:9740 --node-id '<nodeId>' --password-file limited-password.txt\n\nCopy the node public key from your daemon's getinfo response. Save the http-password-limited-access value from phoenix.conf in the password file. Registration is offline. History starts at Unix millisecond 0 unless --history-from-millis sets a later inclusive start. Native sync uses whole-satoshi payment history. For millisatoshi-exact CSV payments, run clams-cli connection import phoenixd --help. Run clams-cli config connection add phoenixd for JSON settings."
    )]
    Phoenixd {
        #[command(flatten)]
        node: lightning::NodeArgs,
        #[doc = "Phoenixd API root. Use HTTPS, or HTTP on a literal loopback IP or onion endpoint. Supply --node-id and --password-file."]
        #[arg(long, requires_all = ["node_id", "password_file"], value_name = "URL")]
        endpoint: Option<String>,
        #[doc = "Inclusive earliest payment to sync, in Unix milliseconds. Omit to include the daemon's full available history."]
        #[arg(long, requires = "endpoint", value_name = "MILLIS")]
        history_from_millis: Option<u64>,
        #[doc = "File containing Phoenixd's limited-access password."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        password_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private HTTPS endpoint."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "Nostr Wallet Connect history from the wallet's pairing string."]
    #[command(
        after_help = "Example:\n  clams-cli connection add nwc --label Spending --pairing-file pairing.txt\n\nUse the pairing string exported by your wallet. It contains a client secret. If you register the label first, attach the pairing file later with clams-cli connection configure --connection Spending --pairing-file pairing.txt."
    )]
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
        after_help = "Pass your public receive descriptor with --descriptor or --descriptor-file. If change uses a separate descriptor, add --change-descriptor or --change-descriptor-file. A multipath descriptor already includes its branches. Each file contains one public descriptor in UTF-8 text. Quote descriptor strings in the shell. Fixed descriptors track one script; ranged descriptors start at zero with a gap of 20. --end-exclusive alone selects a finite range; --gap-limit selects gap discovery. Run clams-cli config connection add descriptor for custom per-definition ranges.\n\nExample:\n  clams-cli connection add descriptor --label Savings --descriptor-file receive.txt --change-descriptor-file change.txt --network bitcoin"
    )]
    Descriptor {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        wallet: bitcoin::DescriptorArgs,
    },
    #[doc = "Bitcoin history for a fixed set of addresses."]
    #[command(
        after_help = "Example:\n  clams-cli connection add address --label Donations --address '<first-address>' --address '<second-address>'\n\nTracks exactly these addresses. Clams selects the network when the addresses identify a single network. Use --network for ambiguous test addresses, and --source UUID when the book contains several Bitcoin sources. Run clams-cli config connection add address for a JSON example."
    )]
    Address {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        wallet: bitcoin::AddressArgs,
    },
    #[doc = "Liquid wallet from watch-only confidential descriptors."]
    #[command(
        after_help = "Example:\n  clams-cli connection add liquid-descriptor --label Savings --descriptor-file receive.txt --descriptor-file change.txt --end-exclusive 50\n\nEach UTF-8 export contains one ct(slip77(...),elwpkh(...)) descriptor per nonempty line. Export separate single-path receive and change members. The example scans indices 0 through 49 on each branch. For fixed keys, pass --end-exclusive 1 and leave --start at its default of 0. Use --config for different ranges per member. Run clams-cli config connection add liquid-descriptor for the JSON fields."
    )]
    LiquidDescriptor {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        members: liquid::MemberArgs,
    },
    #[doc = "Import Phoenix payment-history CSV files with connection import phoenix."]
    #[command(
        after_help = "Register the wallet with --label Mobile. Then import its payment-history export with clams-cli connection import phoenix --connection Mobile --input payments.csv --network bitcoin. Choose the network used by the wallet."
    )]
    Phoenix(Named),
    #[doc = "Import mapped CSV files with connection import custom."]
    #[command(
        after_help = "Register a statement source with --label Exchange. Run clams-cli config connection import custom --example > mapping.json and edit the mapping for your CSV. Run clams-cli connection import custom --help for the import flags."
    )]
    Custom(Named),
    #[doc = "Import River Account Activity CSV files with connection import river."]
    #[command(
        after_help = "Register the account with --label River. Then run clams-cli connection import river --connection River --input activity.csv using the Account Activity export. For USD trades, see --usd-asset in the import help."
    )]
    River(Named),
    #[doc = "Provider history through an installed connector plugin."]
    #[command(
        after_help = "Run clams-cli plugin list to find an installed connector. Use its ID with --plugin and choose a local --label. The registration receipt gives the authorization command for that connection."
    )]
    Plugin {
        #[command(flatten)]
        name: Named,
        #[doc = "Installed connector plugin ID from plugin list. After adding, run connection authorize."]
        #[arg(long, value_name = "ID")]
        plugin: String,
    },
}
