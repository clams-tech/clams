#![doc = r" Arguments of connection configure."]

use super::{Args, PathBuf};

#[derive(Args)]
#[command(
    after_help = "The connection's stored kind selects how the settings file is read. Configuration contacts no provider and rejects unknown fields. Credential files (--rune-file, --macaroon-file, --lnc-pairing-file, --password-file, --ca-file) are checked locally and saved with the settings in one write, kept apart from the public settings and excluded from backups unless --include-credentials is selected; connection sync uses only saved credentials. Credential files without --config or --pairing-file replace only the saved credentials, checked against the saved settings. An authentication file (rune, macaroon, LNC pairing or password) replaces the connection's whole saved set, including its optional CA, so supply a private CA again when required; --ca-file alone keeps the saved authentication. Settings that differ from the saved ones drop the saved credentials unless credential files come in the same command; liquid-descriptor and nwc save theirs from the settings. A flag the kind does not accept is rejected before anything is written, and a rejected setting or credential writes nothing. Plugin connections have no settings to configure; authorize them with connection authorize. Run connection kinds for example settings.

source_id (address, xpub, descriptor, liquid-descriptor) is optional and names the onchain source the connection syncs through. When it is omitted, configure stores the only live onchain source on the connection's chain (bitcoin, or liquid for liquid-descriptor); with no such source it fails and asks for onchain add, and with several it fails listing each source's label and UUID. Either rejection writes nothing. The stored source never changes when sources are added later.

source_id (address, xpub, descriptor, liquid-descriptor) is optional and names the onchain source the connection syncs through. When it is omitted, configure stores the only live onchain source on the connection's chain (bitcoin, or liquid for liquid-descriptor); with no such source it fails and asks for onchain add, and with several it fails listing each source's label and UUID. Either rejection writes nothing. The stored source never changes when sources are added later.

core-ln:
  Settings JSON requires sync_profile, transport, endpoint, node_id and network. transport accepts rest or commando. REST uses an HTTPS URL. Commando uses node_id@host:port, with the endpoint node ID matching node_id; it uses Noise and rejects --ca-file. sync_profile accepts settlement_history, settlement_and_native_movements, settlement_and_native_movements_and_peer_channels, or native_history. Page sizes, response limits and the request timeout are fixed. Credentials: --rune-file with one read-only rune, checked against sync_profile, and --ca-file for REST with a private CA.

lnd:
  Settings JSON requires transport (rest, grpc or lnc), a transport-specific endpoint, node_id and network. Profile is optional and defaults to settlement_history; the tagged profiles are settlement_history and settlement_and_native with transaction_start_height. All transports support both profiles. Runs with the settlement_and_native profile always apply the bounded node-wallet opening and wallet-receipt journals; there is no setting to disable them. Assumptions and unsupported evidence remain in balance-sheet issues. REST uses HTTPS. A gRPC endpoint must be a bare HTTPS origin with an explicit port and no path. An LNC endpoint is the mailbox host:port. Page sizes, channel row caps, response limits and the request timeout are fixed. Credentials: --macaroon-file for REST or gRPC, checked against the profile's read-only methods, or --lnc-pairing-file for LNC, and optionally --ca-file. Pairing JSON accepts only server_host, pairing_phrase, local_key and optional remote_key, at most 64 KiB; server_host must match the configured mailbox host:port, and an omitted or empty remote_key selects XX pairing. LNC checks the handshake macaroon against the read-only profile before its first RPC at sync, and a completed sync saves the node's key for later sessions.

nwc:
  Configured with --pairing-file instead of --config: a file holding the wallet's nostr+walletconnect://<service-pubkey>?relay=<wss-url>&secret=<hex> pairing string, which may name up to 4 relays. The service key and relays become the settings and the client key is derived from the secret. The secret is stored as private connection material, excluded from backups unless --include-credentials is selected. Optionally --ca-file for the WSS relay. The network is not configured: each sync records the network the wallet reports.

phoenixd:
  Settings JSON requires endpoint, node_id, network and history_from_millis. Each sync pages until it reaches the end of history or its deadline, and the next sync continues where it stopped. Native sync journals completed Lightning payments from Phoenixd's whole-satoshi amounts; outgoing fees are truncated to whole satoshis. Liquidity, splice and channel-close payments and unrecognized records are kept and raised as journal issues. For millisatoshi-exact fees, use connection import phoenixd with a CSV export. Credentials: --password-file with Phoenixd's limited-access password (http-password-limited-access in phoenix.conf), never its full-access password; Phoenixd cannot prove that scope remotely. Optionally --ca-file for its HTTPS endpoint.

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
  clams-cli connection configure --connection 'My node' --rune-file new-rune.txt"
)]
pub(crate) struct ConfigureArgs {
    #[doc = r" Registered connection UUID or case-sensitive exact label. Ambiguous matches are rejected."]
    #[arg(long, value_name = "CONNECTION")]
    pub connection: String,
    #[doc = r" JSON settings file for the connection's kind, at most 64 KiB. Not used by nwc."]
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
        ],
        conflicts_with = "pairing_file"
    )]
    pub config: Option<PathBuf>,
    #[doc = r" nwc only: file holding the wallet's nostr+walletconnect:// pairing string."]
    #[arg(long, value_name = "FILE")]
    pub pairing_file: Option<PathBuf>,
    #[command(flatten)]
    pub credentials: super::credentials::CredentialArgs,
}
