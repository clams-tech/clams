#![doc = r" Arguments of connection sync."]

use super::{Args, sync_timeout::SyncTimeout};

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams connection sync\n  clams connection sync Savings\n  clams connection sync --no-process\n  clams connection sync --full --dry-run\n\nSyncs one connection or every configured connection with its saved credentials, then runs incremental journal processing automatically unless --no-process is given. Run `clams connection sync --help` for per-kind details, --full removal rules and JSON schema.",
    after_long_help = "Examples:
  clams connection sync
  clams connection sync Savings
  clams connection sync --full --dry-run --json

The connection's stored kind selects its sync. Sync uses only the credentials saved by connection add or connection update and takes no credential files; a configured connection with none saved fails, naming the connection update flag that saves them. Credentials are excluded from backups unless --include-credentials is selected. Failures exit with status 1; --json includes the caused_by chain.

By kind:
  core-ln, lnd: the saved rune, macaroon or LNC pairing, and optional CA. LNC checks that the handshake macaroon is read-only and authorizes every method Clams calls before its first RPC, and a completed sync saves the node's key for later sessions.
  phoenixd: the saved limited-access password and optional CA. Native sync journals completed Lightning payments; connection update --help explains amount precision.
  nwc: the pairing secret and optional CA saved by connection update. Each sync records the network the wallet reports. Relay failures name the failing request step without exposing credentials or relay URLs.
  address, xpub, descriptor: no credentials; sync uses the saved onchain source.
  liquid-descriptor: no credentials; sync fetches confirmed history and automatically opens owned amounts with the saved viewing descriptors. Unavailable amounts remain explicit accounting unknowns. A default backup retains accounting facts; restore an --include-credentials backup or configure the confidential descriptors again to continue syncing. Each sync reads block 0 from the source, and once the first sync has stored the genesis, a source serving another genesis fails the sync before writing; configure a source on the same network, or delete and re-add the connection to switch networks.
Every kind resumes from its stored cursor or scan position. --full instead ignores them and fetches the connection's whole history again, overwriting each archived row with the provider's answer; once the pass reaches the end it removes every archived row the provider no longer returned and stores the new position in the same transaction. A pass stopped by --timeout-seconds, Ctrl-C or a failure removes nothing and keeps the old position, and the next sync resumes as before. Each connection reports full_pass in JSON (complete, incomplete, or null without --full) and in its human line: complete means the removal committed, even if LND's chain fill fails afterwards and the row reports that failure. --full removes rows, so it asks you to type yes at an interactive terminal and requires --yes in scripts, without a terminal on stdin or with --json; --full --dry-run lists the connections that would be fully resynced without prompting, writing or contacting a provider, and reports status=dry_run. Without a connection argument one confirmation covers every connection. Run journals process afterwards to build accounting records offline; it picks up removed rows.

Without a connection argument, every configured connection syncs in turn with its saved credentials. Import-only and unconfigured connections are skipped. One connection failing does not stop the rest. --timeout-seconds bounds the whole invocation: connections not started before it are reported and resume on the next run. Ctrl-C stops at the next safe boundary. Each connection's outcome is printed; when per-connection rows are produced, --json prints one result on stdout with schema clams.connection-sync.v1 (for both single- and all-connection runs), selected, disposition, next_command and rows of {connection_id, kind, status, data_revision, stop, error_code, error_reason, full_pass, detail}, where error_reason is the specific snake_case reason a request was rejected (for example liquid_network_mismatch or liquid_policy_asset_unknown) or null, with a credential-free error_detail for specific provider failures, and detail holds the family-specific sync counters or null; status is import_required or unconfigured for a skipped connection and not_attempted for one not started, and no duplicate error envelope is written to stderr. When an invocation fails before any row is produced (for example a missing book, unknown or unconfigured connection, or pre-sync rejection), --json writes nothing to stdout and writes only one clams.error.v1 object to stderr. --plain prints key/value lines (rows.0.status). Exit 0 unless a connection failed (1) or the run was interrupted (130)."
)]
pub(crate) struct SyncArgs {
    #[doc = "Configured connection UUID or label (case-insensitive when unambiguous). Ambiguous matches are rejected. Omit to sync every connection."]
    #[arg(value_name = "CONNECTION")]
    pub connection: Option<String>,
    #[doc = r" Fetch the whole history again and remove archived rows the provider no longer returns."]
    #[arg(long)]
    pub full: bool,
    #[doc = r" Skip automatic incremental journal processing after syncing."]
    #[arg(long)]
    pub no_process: bool,
    #[command(flatten)]
    pub confirm: FullSyncConfirmArgs,
    #[command(flatten)]
    pub timeout: SyncTimeout,
}

#[derive(Args)]
pub(crate) struct FullSyncConfirmArgs {
    #[doc = r" With --full: list the connections that would be fully resynced, without prompting, writing or contacting a provider."]
    #[arg(short = 'n', long, requires = "full")]
    pub dry_run: bool,
    #[doc = r" With --full: confirm the removal without prompting; required in scripts, without a terminal on stdin and with --json."]
    #[arg(short, long, requires = "full")]
    pub yes: bool,
}
