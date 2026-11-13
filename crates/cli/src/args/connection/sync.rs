#![doc = r" Arguments of connection sync."]

use super::{Args, PathBuf, sync_timeout::SyncTimeout};

#[derive(Args)]
#[command(
    after_help = "The connection's stored kind selects its sync. Saved credentials are reused automatically. A credential file replaces the complete saved set for that connection, including its optional CA; supply a private CA again when required. A flag the kind does not accept is rejected before any write or network access. Credentials are excluded from backups unless --include-credentials is selected. Failures exit with status 1; --json includes the caused_by chain.

First sync by kind:
  core-ln: --rune-file with one read-only rune, and --ca-file for REST with a private CA. Commando uses Noise and rejects --ca-file. The rune and CA are remembered after local credential validation, before contacting the node.
  lnd: --macaroon-file for REST or direct gRPC, or --lnc-pairing-file for LNC, and optionally --ca-file. Pairing JSON accepts only server_host, pairing_phrase, local_key and optional remote_key, at most 64 KiB; server_host must match the configured mailbox host:port, and an omitted or empty remote_key selects XX pairing. LNC checks the handshake macaroon against the read-only profile before its first RPC and is remembered after a successful read-only sync.
  nwc: no credential file; the secret saved by connection configure --pairing-file is used. Optionally --ca-file for the WSS relay, remembered after a successful read-only relay sync. Each sync records the network the wallet reports. Relay failures name the failing request step without exposing credentials or relay URLs.
  phoenixd: --password-file with Phoenixd's limited-access password (http-password-limited-access in phoenix.conf), never its full-access password; Phoenixd cannot prove that scope remotely. Optionally --ca-file for its HTTPS endpoint. Both are remembered after local validation, before contacting the node. Native sync journals completed Lightning payments; connection configure --help explains amount precision.
  address, xpub, descriptor: no credentials; sync uses the saved onchain source.
  liquid-descriptor: no credentials; sync fetches confirmed history and automatically opens owned amounts with the saved viewing descriptors. Unavailable amounts remain explicit accounting unknowns. A default backup retains accounting facts; restore an --include-credentials backup or configure the confidential descriptors again to continue syncing. Each sync reads block 0 from the source, and once the first sync has stored the genesis, a source serving another genesis fails the sync before writing; configure a source on the same network, or delete and re-add the connection to switch networks.
Every kind resumes from its stored cursor or scan position. --full instead ignores them and fetches the connection's whole history again, overwriting each archived row with the provider's answer; once the pass reaches the end it removes every archived row the provider no longer returned and stores the new position in the same transaction. A pass stopped by --timeout-seconds, Ctrl-C or a failure removes nothing and keeps the old position, and the next sync resumes as before. Each connection reports full_pass in JSON (complete, incomplete, or null without --full) and in its human line: complete means the removal committed, even if LND's chain fill fails afterwards and the row reports that failure. --full removes rows, so it asks you to type yes at an interactive terminal and requires --yes in scripts, without a terminal on stdin or with --json; --full --dry-run lists the connections that would be fully resynced without prompting, writing or contacting a provider, and reports status=dry_run. Without --connection one confirmation covers every connection. Run journals process afterwards to build accounting records offline; it picks up removed rows.

Without --connection, every configured connection syncs in turn with its saved credentials; credential flags require --connection. Import-only and unconfigured connections are skipped. One connection failing does not stop the rest. --timeout-seconds bounds the whole invocation: connections not started before it are reported and resume on the next run. Ctrl-C stops at the next safe boundary. Each connection's outcome is printed; --json prints one result with schema clams.connection-sync.v1, selected, disposition and rows of {connection_id, kind, status, data_revision, stop, error_code, error_reason, full_pass}, where error_reason is the specific snake_case reason a request was rejected (for example liquid_network_mismatch or liquid_policy_asset_unknown) or null, with a credential-free error_detail for specific provider failures; status is import_required or unconfigured for a skipped connection and not_attempted for one not started. --plain prints key/value lines (rows.0.status). Exit 0 unless a connection failed (1) or the run was interrupted (130)."
)]
pub(crate) struct SyncArgs {
    #[doc = "Configured connection UUID or case-sensitive exact label. Ambiguous matches are rejected. Omit to sync every connection."]
    #[arg(long, value_name = "CONNECTION")]
    pub connection: Option<String>,
    #[doc = r" lnd: REST/gRPC macaroon authorizing the selected profile's exact read-only methods."]
    #[arg(
        long,
        value_name = "FILE",
        requires = "connection",
        conflicts_with = "lnc_pairing_file"
    )]
    pub macaroon_file: Option<PathBuf>,
    #[doc = r" lnd: LNC pairing JSON, used instead of a macaroon file."]
    #[arg(long, value_name = "FILE", requires = "connection")]
    pub lnc_pairing_file: Option<PathBuf>,
    #[doc = r" core-ln: file containing one read-only Core Lightning rune."]
    #[arg(long, value_name = "FILE", requires = "connection")]
    pub rune_file: Option<PathBuf>,
    #[doc = r" phoenixd: limited-access password file. Surrounding whitespace is trimmed."]
    #[arg(long, value_name = "FILE", requires = "connection")]
    pub password_file: Option<PathBuf>,
    #[doc = r" core-ln, lnd, nwc, phoenixd: optional PEM CA for the provider's TLS endpoint."]
    #[arg(long, value_name = "FILE", requires = "connection")]
    pub ca_file: Option<PathBuf>,
    #[doc = r" Fetch the whole history again and remove archived rows the provider no longer returns."]
    #[arg(long)]
    pub full: bool,
    #[doc = r" With --full: list the connections that would be fully resynced, without prompting, writing or contacting a provider."]
    #[arg(long, requires = "full")]
    pub dry_run: bool,
    #[doc = r" With --full: confirm the removal without prompting; required in scripts, without a terminal on stdin and with --json."]
    #[arg(long, requires = "full")]
    pub yes: bool,
    #[command(flatten)]
    pub timeout: SyncTimeout,
}
