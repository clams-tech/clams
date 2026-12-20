#![doc = "Arguments of connection update: label, provider settings, credentials and dry-run."]

use super::add::ScriptTypeArg;
use super::{Args, PathBuf};

#[derive(Args)]
#[command(group(clap::ArgGroup::new("connection_edits").required(true).multiple(true).args([
    "label",
    "config",
    "pairing_file",
    "endpoint",
    "options",
    "mapping",
    "template",
    "rune",
    "macaroon",
    "lnc_pairing",
    "password",
    "ca",
    "policy_asset",
    "script_type",
    "xpub_file",
])))]
#[command(
    after_help = "Examples:\n  clams connection update 'My wallet' --label 'Savings wallet'\n  clams connection update 'My node' --rune-file new-rune.txt\n  clams connection update Home --option account=treasury --dry-run\n\nUpdates label, settings or saved credentials offline. Run `clams connection update --help` for per-kind details.",
    after_long_help = after_help()
)]
pub(crate) struct UpdateArgs {
    #[doc = "Registered active connection UUID or label. Ambiguous matches are rejected."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
    #[doc = "New nonempty display label, at most 512 bytes, without control characters, unique among live connections."]
    #[arg(long)]
    pub label: Option<String>,
    #[doc = "JSON settings file for the connection's kind, at most 64 KiB. Run clams config connection add KIND for fields. NWC uses --pairing-file."]
    #[arg(long, value_name = "FILE", conflicts_with_all = ["pairing_file", "mapping", "template"])]
    pub config: Option<PathBuf>,
    #[doc = "nwc only: file holding the wallet's nostr+walletconnect:// pairing string."]
    #[arg(long, value_name = "FILE")]
    pub pairing_file: Option<PathBuf>,
    #[doc = "core-ln, lnd, phoenixd or plugin: replace the endpoint URL/host without replacing saved credentials."]
    #[arg(long, value_name = "URL", conflicts_with_all = ["config", "pairing_file", "mapping", "template"])]
    pub endpoint: Option<String>,
    #[doc = "plugin only: update or add a connector option as NAME=VALUE (omitted options keep their saved values)."]
    #[arg(long = "option", value_name = "NAME=VALUE", conflicts_with_all = ["config", "pairing_file", "mapping", "template"])]
    pub options: Vec<String>,
    #[doc = "liquid-descriptor only: replace the native policy asset ID for a custom Liquid network (64 hex chars)."]
    #[arg(long, value_name = "ASSET_ID", conflicts_with_all = ["config", "pairing_file", "endpoint", "options", "mapping", "template", "script_type", "xpub_file"])]
    pub policy_asset: Option<String>,
    #[doc = "xpub only: script types to scan (`pkh`, `sh-wpkh`, `wpkh`, `tr`). Without --xpub-file, sets the script types scanned on the saved xpub while keeping existing matching branches in place. With --xpub-file, adds the supplied account key with these script types."]
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        conflicts_with_all = ["config", "pairing_file", "endpoint", "options", "mapping", "template", "policy_asset"]
    )]
    pub script_type: Vec<ScriptTypeArg>,
    #[doc = "xpub only: UTF-8 file containing an additional account extended public key (`xpub`, `ypub`, `zpub`, `tpub`, `upub`, `vpub`, or `-` for stdin) to add to this xpub connection on receive (m/0) and change (m/1) with gap limit 20."]
    #[arg(
        long,
        value_name = "FILE",
        conflicts_with_all = ["config", "pairing_file", "endpoint", "options", "mapping", "template", "policy_asset"]
    )]
    pub xpub_file: Option<PathBuf>,
    #[command(flatten)]
    pub mapping: super::custom::MappingArgs,
    #[command(flatten)]
    pub credentials: super::credentials::CredentialArgs,
    #[doc = "Validate the proposed update without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

fn after_help() -> String {
    let rune = super::node_help::core_ln_rune();
    let macaroon = super::node_help::lnd_macaroon();
    format!(
        "Examples:
  clams connection update 'My wallet' --label 'Savings wallet'
  clams connection update 'My node' --rune-file new-rune.txt
  clams connection update Home --option account=treasury --dry-run --json
  clams connection update 'Liquid wallet' --config liquid.json

Updates a connection's display label, provider settings, saved credentials, or any combination offline without contacting a provider. Omitted fields keep their saved values. Credential files (--rune-file, --macaroon-file, --lnc-pairing-file, --password-file, --ca-file) are validated locally and saved apart from public settings, excluded from backups unless --include-credentials is selected. An authentication file replaces the whole saved set including its optional CA; --ca-file alone keeps the saved authentication. --dry-run validates every supplied edit without writing. JSON uses schema clams.connection-update.v1.

core-ln:
  Settings JSON requires transport, endpoint, node_id and network. transport accepts rest or commando. REST uses an HTTPS URL. Commando uses node_id@host:port; it uses Noise and rejects --ca-file. Credentials: {rune}, and --ca-file for REST with a private CA.

lnd:
  Settings JSON requires transport (rest, grpc or lnc), a transport-specific endpoint, node_id and network. Every run applies the bounded node-wallet opening and wallet-receipt journals; there is no setting to disable them. Assumptions and unsupported evidence remain in balance-sheet issues. Credentials: {macaroon} for REST or gRPC, or --lnc-pairing-file for LNC (run clams config connection add lnd --input lnc-pairing for its JSON fields), and optionally --ca-file.

nwc:
  Updated with --pairing-file instead of --config: a file holding the wallet's nostr+walletconnect:// pairing string (client secret stored privately), plus optional --ca-file.

phoenixd:
  Settings JSON requires endpoint, node_id, network and history_from_millis. Native sync journals completed Lightning payments from whole-satoshi amounts; use connection import for millisatoshi-exact CSV fees. Credentials: --password-file (http-password-limited-access) and optional --ca-file.

plugin:
  Updated with --endpoint, --ca-file and --option NAME=VALUE (run clams plugin get ID for endpoint requirements and declared options). Omitting --endpoint keeps the saved endpoint; omitting an --option keeps its saved value. The saved authorization is kept.

custom:
  Updated with --mapping FILE or --template ID to replace the saved statement mapping. Later imports read the new mapping.

address, xpub, descriptor:
  Settings JSON requires network, public definitions/addresses and optional source_id (defaults to the only live Bitcoin source). For xpub connections, use --script-type to update the script types scanned on the saved key (keeping existing matching branches in place), or --xpub-file (with optional --script-type) to add another account key to the connection.

liquid-descriptor:
  Settings JSON contains 1..=4 watch-only confidential ct(slip77(...),elwpkh(...)), elsh(wpkh(...)) or eltr(...) descriptor members (include every receive and change member), optional source_id (liquid electrum or esplora) and optional policy_asset. Use --policy-asset ASSET_ID to update the policy asset without replacing descriptors. Public settings and private viewing material are stored separately (excluded from backups unless --include-credentials is selected). The first sync reads the genesis block hash and registers L-BTC automatically unless already present."
    )
}
