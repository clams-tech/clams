#![doc = "Arguments for listing and rolling back retained statement imports on a connection."]

use super::super::{Args, Subcommand, removal};

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams connection imports list 'River account'\n  clams connection imports list 'River account' --json\n  clams connection imports delete 'River account' <ARCHIVE_ID> --dry-run --json\n  clams connection imports delete 'River account' <ARCHIVE_ID> --yes --json\n\nInspect retained statement files for a connection or roll back retained statement archives from newest to oldest without deleting the whole connection. Native chain CSV imports (`onchain-csv-v1` and `liquid-csv-v1`) merge into the native chain archive and cannot be rolled back per file."
)]
pub(crate) struct ImportsArgs {
    #[command(subcommand)]
    pub command: ImportsCommand,
}

#[derive(Subcommand)]
pub(crate) enum ImportsCommand {
    #[doc = "List retained statement archives for a connection, newest import first."]
    List(ListImportsArgs),
    #[doc = "Roll back the newest retained statement archive from a connection."]
    Delete(DeleteImportArgs),
}

#[derive(Args)]
#[command(
    long_about = "List retained statement archive files imported into one connection, ordered by import revision descending (newest first) then archive ID ascending. Shows archive ID, source, import time, revision, parsed rows, stored events, active head events and original file byte length. Reads local data without contacting a provider or changing the book.",
    after_help = "Examples:\n  clams connection imports list 'River account'\n  clams connection imports list 'River account' --limit 25 --json\n  clams connection imports list 'River account' --cursor '<next>' --json\n\nJSON uses schema clams.connection-imports-list.v1 with connection_id, items and next; pass next to --cursor for another page. Results go to stdout and failures to stderr. Exit 0 includes an empty listing, 1 means lookup, cursor or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct ListImportsArgs {
    #[doc = "Registered connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
    #[doc = "Maximum archives returned in this page (1-1000)."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation cursor returned as next by the previous page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(after_help = removal::help(
    "Examples:\n  clams connection imports delete 'River account' <ARCHIVE_ID> --dry-run --json\n  clams connection imports delete 'River account' <ARCHIVE_ID> --yes --json\n\nRemoves the newest retained statement archive on a connection, its parsed rows and its event revisions in one transaction. Imports must be rolled back from newest to oldest; attempting to delete an older import while newer imports remain is rejected. Events superseded by this archive revert to their latest earlier revision from another retained archive; sole-source events are removed. Releases the file's duplicate-import reservation when no remaining archive on this connection holds the same file, and clears a Custom connection's bound network when its last archive is removed. Saved event metadata is kept; inspect orphaned metadata with `clams metadata list --orphaned` after `clams journals process`. Wallet on-chain and Liquid CSV imports (`onchain-csv-v1`, `liquid-csv-v1`) cannot be rolled back per file; delete and recreate the connection to reset them.\n\nResults go to stdout; prompts, impact notices and errors go to stderr. JSON uses schema clams.connection-imports-delete.v1 with status, connection_id, archive_id, source, removed_events, reverted_events, affected_metadata_events, affected_transfer_links, root_revision and next_command."
))]
pub(crate) struct DeleteImportArgs {
    #[doc = "Registered connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
    #[doc = "Exact archive ID returned by `connection import` or `connection imports list`."]
    #[arg(value_name = "ARCHIVE_ID")]
    pub archive_id: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
