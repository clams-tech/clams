#![doc = "Per-kind registration arguments for offline, atomic connection creation."]

pub(crate) mod bitcoin;
pub(crate) mod lightning;
pub(crate) mod liquid;

use super::{Args, PathBuf, Subcommand};
use crate::args::{NetworkArg, ValueEnum};
use clams_engine::api::catalogue::WalletScriptType;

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
    #[doc = "JSON settings file, at most 64 KiB. Run clams config connection add KIND for fields and examples."]
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
}

#[derive(Args)]
pub(crate) struct XpubArgs {
    #[doc = "UTF-8 file containing one single-signature account extended public key (`xpub`, `ypub`, `zpub`, `tpub`, `upub`, `vpub`, or `-` for stdin). `ypub`/`upub` default to `sh-wpkh` and `zpub`/`vpub` default to `wpkh`; supply one or more --script-type flags for `xpub`/`tpub` or to override. Derives receive (m/0) and change (m/1) branches for each script type. Use --config for custom paths, gaps, or distinct xpubs per script type."]
    #[arg(long, conflicts_with = "config", value_name = "FILE")]
    pub xpub_file: Option<PathBuf>,
    #[doc = "Required with --xpub-file for `xpub`/`tpub`; optional for `ypub`/`upub` (defaults to `sh-wpkh`) and `zpub`/`vpub` (defaults to `wpkh`). Choose `pkh` for legacy, `sh-wpkh` for wrapped segwit, `wpkh` for native segwit or `tr` for Taproot. Repeat (or pass comma-separated values) to scan the same key with multiple script types; distinct BIP44/49/84/86 account xpubs need --config."]
    #[arg(long, value_enum, value_delimiter = ',', requires = "xpub_file")]
    pub script_type: Vec<ScriptTypeArg>,
    #[doc = "Bitcoin network for --xpub-file. Mainnet keys (`xpub`/`ypub`/`zpub`) select bitcoin automatically; test-network keys (`tpub`/`upub`/`vpub`) require testnet, testnet4, signet or regtest."]
    #[arg(long, value_enum, requires = "xpub_file")]
    pub network: Option<NetworkArg>,
    #[doc = "Bitcoin source UUID or exact label for --xpub-file, from onchain list. Omit when the book has one Bitcoin source."]
    #[arg(long, requires = "xpub_file", value_name = "SOURCE")]
    pub source: Option<String>,
}

#[doc = "Bitcoin script types accepted by `connection add xpub --script-type`."]
#[derive(Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum ScriptTypeArg {
    #[doc = "Legacy pay-to-pubkey-hash (BIP 44)."]
    Pkh,
    #[doc = "Wrapped segwit pay-to-witness-pubkey-hash (BIP 49)."]
    ShWpkh,
    #[doc = "Native segwit pay-to-witness-pubkey-hash (BIP 84)."]
    Wpkh,
    #[doc = "Taproot pay-to-taproot (BIP 86)."]
    Tr,
}

impl ScriptTypeArg {
    #[doc = "CLI flag spelling for this script type."]
    #[must_use]
    pub(crate) const fn cli_name(self) -> &'static str {
        match self {
            Self::Pkh => "pkh",
            Self::ShWpkh => "sh-wpkh",
            Self::Wpkh => "wpkh",
            Self::Tr => "tr",
        }
    }
}

impl From<ScriptTypeArg> for WalletScriptType {
    fn from(script_type: ScriptTypeArg) -> Self {
        match script_type {
            ScriptTypeArg::Pkh => Self::Pkh,
            ScriptTypeArg::ShWpkh => Self::ShWpkh,
            ScriptTypeArg::Wpkh => Self::Wpkh,
            ScriptTypeArg::Tr => Self::Tr,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum AddKind {
    #[doc = "Core Lightning node via REST or Commando."]
    #[command(after_help = super::node_help::core_ln_add())]
    CoreLn {
        #[command(flatten)]
        node: lightning::NodeArgs,
        #[doc = "HTTPS REST URL, or Commando `node_id@host:port` with --transport commando. Supply --rune-file (and --node-id for REST)."]
        #[arg(long, requires = "rune_file", value_name = "ENDPOINT")]
        endpoint: Option<String>,
        #[doc = "Transport for --endpoint. Omit for REST. Select commando for direct Noise connections (`node_id@host:port`)."]
        #[arg(long, value_enum, requires = "endpoint")]
        transport: Option<lightning::CoreLnApi>,
        #[doc = "Bitcoin onchain source UUID or exact label supplying the node wallet's chain history. Omit when exactly one Bitcoin source is registered."]
        #[arg(long, requires = "endpoint", value_name = "SOURCE")]
        source: Option<String>,
        #[doc = "File containing the node's read-only rune; it must allow every method Clams calls."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        rune_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private REST endpoint."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "LND node via REST, gRPC or Lightning Node Connect."]
    #[command(after_help = super::node_help::lnd_add())]
    Lnd {
        #[command(flatten)]
        node: lightning::NodeArgs,
        #[doc = "LND endpoint: HTTPS URL for gRPC/REST, or LNC mailbox host:port (for example mailbox.terminal.lightning.today:443) for --transport lnc."]
        #[arg(long, requires = "node_id", value_name = "URL")]
        endpoint: Option<String>,
        #[doc = "Transport for --endpoint: grpc (default), rest, or lnc (auto-selected when --lnc-pairing-file is passed)."]
        #[arg(long, value_enum, requires = "endpoint")]
        transport: Option<lightning::LndApi>,
        #[doc = "Bitcoin onchain source UUID or exact label supplying the node wallet's chain history. Omit when exactly one Bitcoin source is registered."]
        #[arg(long, requires = "endpoint", value_name = "SOURCE")]
        source: Option<String>,
        #[doc = "Read-only macaroon for REST or gRPC; it must authorize every method Clams calls."]
        #[arg(
            long,
            requires = "node_input",
            conflicts_with = "lnc_pairing_file",
            value_name = "FILE"
        )]
        macaroon_file: Option<PathBuf>,
        #[doc = "Lightning Node Connect pairing JSON for --transport lnc (or --config FILE). Run clams config connection add lnd --input lnc-pairing for fields."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        lnc_pairing_file: Option<PathBuf>,
        #[doc = "PEM authority certificate for a private TLS endpoint."]
        #[arg(long, requires = "node_input", value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "Phoenixd node via its read-only HTTP API or payment-history CSV imports."]
    #[command(
        after_help = "Examples:\n  clams connection add phoenixd --label Home --endpoint http://127.0.0.1:9740 --node-id '<nodeId>' --password-file limited-password.txt\n  clams connection add phoenixd --label Offline\n\nCopy the node public key from your daemon's getinfo response. Save the http-password-limited-access value from phoenix.conf in the password file. Registration is offline. History starts at Unix millisecond 0 unless --history-from-millis sets a later inclusive start. Native sync uses whole-satoshi payment history. For millisatoshi-exact CSV payments, run clams connection import --help. Run clams config connection add phoenixd for JSON settings. JSON uses schema clams.connection-add.v1."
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
        after_help = "Example:\n  clams connection add nwc --label Spending --pairing-file pairing.txt\n\nUse the pairing string exported by your wallet. It contains a client secret. Update the pairing file later with clams connection update Spending --pairing-file pairing.txt. JSON uses schema clams.connection-add.v1."
    )]
    Nwc {
        #[command(flatten)]
        name: Named,
        #[doc = "File containing the wallet's nostr+walletconnect:// pairing string."]
        #[arg(long, value_name = "FILE")]
        pairing_file: PathBuf,
        #[doc = "PEM authority certificate for a private relay."]
        #[arg(long, value_name = "FILE")]
        ca_file: Option<PathBuf>,
    },
    #[doc = "Bitcoin wallet from an extended public key."]
    #[command(
        group(clap::ArgGroup::new("xpub_input").required(true).args(["config", "xpub_file"])),
        after_help = "Examples:\n  clams connection add xpub --label Savings --xpub-file zpub.txt\n  clams connection add xpub --label Savings --xpub-file xpub.txt --script-type wpkh\n  clams connection add xpub --label Savings --xpub-file xpub.txt --script-type wpkh --script-type sh-wpkh\n\nPass `-` to --xpub-file to read the key from stdin. Mainnet keys (`xpub`, `ypub`, `zpub`) select bitcoin automatically; `ypub`/`upub` default to `sh-wpkh` and `zpub`/`vpub` default to `wpkh`. The account shortcut starts at index 0 on receive (m/0) and change (m/1), with a discovery gap of 20 consecutive unused addresses per branch for each selected --script-type. Repeat --script-type (or separate values with commas) only when the same key is used across multiple script types; wallets with distinct BIP44/49/84/86 account xpubs need --config. Run clams config connection add xpub for custom paths, multiple xpubs and scan ranges. After registration, run clams connection sync Savings. JSON uses schema clams.connection-add.v1."
    )]
    Xpub {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        account: XpubArgs,
    },
    #[doc = "Bitcoin wallet from public output descriptors."]
    #[command(
        group(clap::ArgGroup::new("descriptor_input").required(true).args(["config", "descriptor_file"])),
        after_help = "Pass your public receive descriptor with --descriptor-file (`-` for stdin). If change uses a separate descriptor, add --change-descriptor-file (`-` for stdin). A multipath descriptor already includes its branches. Each file contains one public descriptor in UTF-8 text. Fixed descriptors track one script; ranged descriptors start at zero with a gap of 20. --end-exclusive alone selects a finite range; --gap-limit selects gap discovery. Run clams config connection add descriptor for custom per-definition ranges. JSON uses schema clams.connection-add.v1.\n\nExample:\n  clams connection add descriptor --label Savings --descriptor-file receive.txt --change-descriptor-file change.txt --network bitcoin"
    )]
    Descriptor {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        wallet: bitcoin::DescriptorArgs,
    },
    #[doc = "Bitcoin history for a fixed set of addresses."]
    #[command(
        group(clap::ArgGroup::new("address_input").required(true).args(["config", "address"])),
        after_help = "Example:\n  clams connection add address --label Donations --address '<first-address>' --address '<second-address>'\n\nTracks exactly these addresses. Clams selects the network when the addresses identify a single network. Use --network for ambiguous test addresses, and --source UUID when the book contains several Bitcoin sources. Run clams config connection add address for a JSON example. JSON uses schema clams.connection-add.v1."
    )]
    Address {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        wallet: bitcoin::AddressArgs,
    },
    #[doc = "Liquid wallet from watch-only confidential descriptors."]
    #[command(
        group(clap::ArgGroup::new("liquid_input").required(true).args(["config", "descriptor_file"])),
        after_help = "Example:\n  clams connection add liquid-descriptor --label Savings --descriptor-file receive.txt --descriptor-file change.txt --end-exclusive 50\n\nEach UTF-8 export contains one ct(slip77(...),elwpkh(...)) descriptor per nonempty line. Export separate single-path receive and change members. The example scans indices 0 through 49 on each branch. For fixed keys, pass --end-exclusive 1 and leave --start at its default of 0. Use --config for different ranges per member. Run clams config connection add liquid-descriptor for the JSON fields. JSON uses schema clams.connection-add.v1."
    )]
    LiquidDescriptor {
        #[command(flatten)]
        file: FileArgs,
        #[command(flatten)]
        members: liquid::MemberArgs,
    },
    #[doc = "Import Phoenix payment-history CSV files with connection import."]
    #[command(
        after_help = "Examples:\n  clams connection add phoenix --label Mobile\n  clams connection import Mobile payments.csv\n\nRegister the wallet with --label Mobile. Then import its payment-history export with clams connection import Mobile payments.csv. JSON uses schema clams.connection-add.v1."
    )]
    Phoenix(Named),
    #[doc = "Exchange, wallet or node exports read through a saved statement mapping."]
    #[command(
        after_help = "Examples:\n  clams connection add custom --label Gemini --template gemini\n  clams connection add custom --label Exchange --mapping mapping.json\n\nSupply exactly one of --template or --mapping. Every import of the connection reads its exports with this mapping, so their records keep the same identities; change it later with clams connection update LABEL --mapping FILE. Bundled templates are gemini, kraken and node-invoices; plugin list shows installed CSV templates. Run clams config connection import --example > mapping.json for an editable mapping. Each fiat quote currency the mapping names that the book lacks is registered with it when the rates service supports it; register a stablecoin with asset add first. Onchain and Liquid mappings import into their wallet connections instead. Then run clams connection import LABEL FILE. JSON uses schema clams.connection-add.v1."
    )]
    Custom {
        #[command(flatten)]
        name: Named,
        #[command(flatten)]
        mapping: super::custom::MappingArgs,
    },
    #[doc = "Import River Account Activity CSV files with connection import."]
    #[command(
        after_help = "Examples:\n  clams connection add river --label River\n  clams connection import River activity.csv\n\nRegister the account with --label River. Then run clams connection import River activity.csv using the Account Activity export. USD trades use the book's USD fiat asset, which registration adds when the book has none. JSON uses schema clams.connection-add.v1."
    )]
    River(Named),
    #[doc = "Provider history through an installed connector plugin."]
    #[command(
        after_help = "Example:\n  clams connection add plugin --label Home --plugin acme --endpoint https://node.local:8443 --ca-file ca.pem --option account=main\n\nRun clams plugin list to find an installed connector and clams plugin get ID to inspect whether it requires --endpoint and what --option NAME=VALUE pairs it declares. Use its ID with --plugin and choose a local --label. A connector whose manifest sets user_endpoint = true syncs from a server you run: --endpoint is then required and names it, as an https:// URL or http:// to a literal loopback address such as http://127.0.0.1:8080; any other connector refuses --endpoint. --ca-file adds a PEM root for that endpoint's TLS certificate and requires --endpoint. Each --option NAME=VALUE sets one option the connector's manifest declares; an unknown name, an invalid value or a missing required option is refused naming the option and listing the declared ones, and omitted options take their declared defaults. The settings are checked against the installed manifest and nothing is contacted. A refused setting writes nothing. The plugin may contact the endpoint, as well as its approved origins, during authorization, sync and revocation. The CA is saved with the connection's credential, kept apart from the public settings and excluded from backups unless --include-credentials is selected. Change the settings later with clams connection update. The registration receipt gives the authorization command for that connection. JSON uses schema clams.connection-add.v1."
    )]
    Plugin {
        #[command(flatten)]
        name: Named,
        #[command(flatten)]
        plugin: PluginArgs,
    },
}

#[doc = "The connector plugin a plugin connection syncs through, its endpoint, CA and options, and how it is authorized."]
#[derive(Args)]
pub(crate) struct PluginArgs {
    #[doc = "Installed connector plugin ID from plugin list."]
    #[arg(long, value_name = "ID")]
    pub plugin: String,
    #[doc = "The server the connector syncs from, when its manifest sets `user_endpoint = true`."]
    #[arg(long, value_name = "URL")]
    pub endpoint: Option<String>,
    #[doc = "PEM authority certificate for a private --endpoint."]
    #[arg(long, requires = "endpoint", value_name = "FILE")]
    pub ca_file: Option<PathBuf>,
    #[doc = "A connector option as NAME=VALUE, from the connector's manifest. Repeat for each option."]
    #[arg(long = "option", value_name = "NAME=VALUE")]
    pub options: Vec<String>,
    #[doc = "Immediately run browser authorization after registering the connection."]
    #[arg(long, conflicts_with = "credential_file")]
    pub authorize: bool,
    #[doc = "Immediately authorize the connection using a read-only API credential file."]
    #[arg(long, value_name = "FILE", conflicts_with = "authorize")]
    pub credential_file: Option<PathBuf>,
    #[doc = "With --authorize, print the authorization URL instead of launching a browser."]
    #[arg(long, requires = "authorize")]
    pub no_open_browser: bool,
    #[doc = "With --authorize, seconds to wait for browser approval, 1 to 600 [default: 600]."]
    #[arg(
        long,
        requires = "authorize",
        value_name = "SECONDS",
        value_parser = clap::value_parser!(u64).range(1..=600)
    )]
    pub timeout_seconds: Option<u64>,
}
