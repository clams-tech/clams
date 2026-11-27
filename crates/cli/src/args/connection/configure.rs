#![doc = r" Arguments of connection configure."]

use super::{Args, PathBuf};

#[derive(Args)]
#[command(after_help = after_help())]
pub(crate) struct ConfigureArgs {
    #[doc = r" Registered connection UUID or case-sensitive exact label. Ambiguous matches are rejected."]
    #[arg(long, value_name = "CONNECTION")]
    pub connection: String,
    #[doc = r" JSON settings file for the connection's kind, at most 64 KiB. Run clams-cli config connection add KIND for the fields. NWC uses --pairing-file."]
    #[arg(
        long,
        value_name = "FILE",
        required_unless_present_any = [
            "pairing_file",
            "rune",
            "macaroon",
            "lnc_pairing",
            "password",
            "ca",
            "endpoint",
            "options",
            "mapping",
            "template",
        ],
        conflicts_with_all = ["pairing_file", "mapping", "template"]
    )]
    pub config: Option<PathBuf>,
    #[doc = r" nwc only: file holding the wallet's nostr+walletconnect:// pairing string."]
    #[arg(long, value_name = "FILE")]
    pub pairing_file: Option<PathBuf>,
    #[doc = r" plugin only: the server the connector syncs from, when its manifest sets `user_endpoint = true`."]
    #[arg(long, value_name = "URL", conflicts_with_all = ["config", "pairing_file"])]
    pub endpoint: Option<String>,
    #[doc = r" plugin only: a connector option as NAME=VALUE. Repeat for each option."]
    #[arg(long = "option", value_name = "NAME=VALUE", conflicts_with_all = ["config", "pairing_file"])]
    pub options: Vec<String>,
    #[command(flatten)]
    pub mapping: super::custom::MappingArgs,
    #[command(flatten)]
    pub credentials: super::credentials::CredentialArgs,
}

fn after_help() -> String {
    let rune = super::node_help::core_ln_rune();
    let macaroon = super::node_help::lnd_macaroon();
    format!(
        "The connection's stored kind selects how the settings file is read. Configuration contacts no provider and rejects unknown fields. Credential files (--rune-file, --macaroon-file, --lnc-pairing-file, --password-file, --ca-file) are checked locally and saved with the settings in one write, kept apart from the public settings and excluded from backups unless --include-credentials is selected; connection sync uses only saved credentials. Credential files without --config or --pairing-file replace only the saved credentials, checked against the saved settings. An authentication file (rune, macaroon, LNC pairing or password) replaces the connection's whole saved set, including its optional CA, so supply a private CA again when required; --ca-file alone keeps the saved authentication. Settings that differ from the saved ones drop the saved credentials unless credential files come in the same command; liquid-descriptor and nwc save theirs from the settings. A flag the kind does not accept is rejected before anything is written, and a rejected setting or credential writes nothing. Run clams-cli config connection add KIND for the fields and an editable example. A custom connection is configured from --mapping FILE or --template ID alone; later imports read the new mapping, and records it identifies differently import as new records.

source_id (address, xpub, descriptor, liquid-descriptor) is optional and names the onchain source the connection syncs through. When it is omitted, configure stores the only live onchain source on the connection's chain (bitcoin, or liquid for liquid-descriptor); with no such source it fails and asks for onchain add, and with several it fails listing each source's label and UUID. Either rejection writes nothing. The stored source never changes when sources are added later.

core-ln:
  Settings JSON requires transport, endpoint, node_id and network. transport accepts rest or commando. REST uses an HTTPS URL. Commando uses node_id@host:port, with the endpoint node ID matching node_id; it uses Noise and rejects --ca-file. Every sync reads the node's full history: invoices, payments, forwards, channel and chain movements, wallet outputs and transactions, and open and closed channels. Page sizes, response limits and the request timeout are fixed. Credentials: {rune}, and --ca-file for REST with a private CA. A rune that can write or misses a method is rejected naming what is wrong, and nothing is written.

lnd:
  Settings JSON requires transport (rest, grpc or lnc), a transport-specific endpoint, node_id and network. Every sync reads the node's full history: invoices, payments, forwards, wallet transactions from genesis, and open and closed channels. Every run applies the bounded node-wallet opening and wallet-receipt journals; there is no setting to disable them. Assumptions and unsupported evidence remain in balance-sheet issues. REST uses HTTPS. A gRPC endpoint must be a bare HTTPS origin with an explicit port and no path. An LNC endpoint is the mailbox host:port. Page sizes, channel row caps, response limits and the request timeout are fixed. Credentials: {macaroon} for REST or gRPC, or --lnc-pairing-file for LNC, and optionally --ca-file. A macaroon that can write or misses a permission is rejected naming what is wrong, and nothing is written. Pairing JSON accepts only server_host, pairing_phrase, local_key and optional remote_key, at most 64 KiB; server_host must match the configured mailbox host:port, and an omitted or empty remote_key selects XX pairing. LNC applies the same macaroon check to the handshake macaroon before its first RPC at sync, and a completed sync saves the node's key for later sessions.

nwc:
  Configured with --pairing-file instead of --config: a file holding the wallet's nostr+walletconnect://<service-pubkey>?relay=<wss-url>&secret=<hex> pairing string, which may name up to 4 relays. The service key and relays become the settings and the client key is derived from the secret. The secret is stored as private connection material, excluded from backups unless --include-credentials is selected. Optionally --ca-file for the WSS relay. The network is not configured: each sync records the network the wallet reports.

phoenixd:
  Settings JSON requires endpoint, node_id, network and history_from_millis. Each sync pages until it reaches the end of history or its deadline, and the next sync continues where it stopped. Native sync journals completed Lightning payments from Phoenixd's whole-satoshi amounts; outgoing fees are truncated to whole satoshis. Liquidity, splice and channel-close payments and unrecognized records are kept and raised as journal issues. For millisatoshi-exact fees, import a CSV export with connection import. Credentials: --password-file with Phoenixd's limited-access password (http-password-limited-access in phoenix.conf), never its full-access password; Phoenixd cannot prove that scope remotely. Optionally --ca-file for its HTTPS endpoint.

plugin:
  Configured with flags instead of --config: --endpoint URL, --ca-file FILE and --option NAME=VALUE, repeated for each option. They replace the connection's whole settings, so repeat every option and the endpoint you keep. The endpoint is required when the connector's manifest sets user_endpoint = true and refused otherwise; it is an https:// URL or http:// to a literal loopback address. Options are checked against the manifest's declarations; omitted options take their declared defaults. --ca-file replaces the endpoint's CA; without it the saved CA is kept while the endpoint stays the same and cleared when the endpoint changes. The saved authorization is kept; authorize again with connection authorize if the new endpoint needs another credential.

address:
  Settings JSON requires network and addresses, with optional source_id. Requests use the onchain source's timeout. Evidence-source labels are derived from the connection. Configuration does not assert ownership.

xpub, descriptor:
  Settings JSON requires an explicit network and public definitions, with optional source_id. Requests use the onchain source's timeout. Each definition selects a finite range or an explicit gap policy. Xpub settings include script type, derivation suffix and optional key origin. Descriptor settings use public Bitcoin output descriptors. Configuration does not assert ownership.

liquid-descriptor:
  Settings JSON contains 1..=4 watch-only confidential ct(slip77(...),elwpkh(...)) descriptor members with start/end_exclusive ranges, an optional source_id naming a liquid onchain source (onchain add --chain liquid --kind electrum or esplora), and an optional policy_asset. Requests use the onchain source's timeout and Tor proxy setting. Include every receive and change member. Spending keys are rejected. Public settings and private viewing material are stored separately in one operation. Changing the members, their ranges, policy_asset or the viewing descriptors makes the next sync scan the wallet again; until a sync finishes, journals process still journals the stored history with status needs_evidence. Changing only source_id keeps the finished scan. The network is not configured: the first sync reads the genesis block hash from the source. On Liquid mainnet and testnet the policy asset is known; any other network needs policy_asset, or the sync fails before writing. The first sync registers the network's L-BTC (code L-BTC, priced as BTC) unless an asset already has its policy-asset reference or the L-BTC code. Viewing material is excluded from backups unless --include-credentials is selected.

Network accepts bitcoin, testnet, testnet4, signet or regtest.

Examples:
  clams-cli connection configure --connection \"Liquid wallet\" --config liquid.json
  clams-cli connection configure --connection Alby --pairing-file alby-nwc.txt
  clams-cli connection configure --connection 'My node' --rune-file new-rune.txt
  clams-cli connection configure --connection Home --endpoint https://node.local:8443 --option account=main"
    )
}
