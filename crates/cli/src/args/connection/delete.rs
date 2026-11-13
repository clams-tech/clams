#![doc = "Arguments and consequences for deleting a local connection and its source archive."]

use super::super::{Args, removal};

#[derive(Args)]
#[command(after_help = removal::help(
    "Examples:\n  clams-cli connection delete --connection UUID --dry-run --json\n  clams-cli connection delete --connection UUID --yes --json\n\nDeletes the connection's archive rows, saved credentials and source claims in one transaction. Connections with retained statement history are rejected. Source-event decisions are retained; decisions with no retained event or journal appear in tag orphans after journals process removes the deleted source's journals. Run journals process next; reports reject the stale generation until it is refreshed. Repeating deletion requires the same confirmation and leaves the book unchanged.\n\nResults go to stdout; prompts and errors go to stderr. JSON uses schema clams.connection-delete.v1 with connection_id, root_revision and status: applied when the connection is deleted, unchanged for an already deleted connection, or dry_run with dry_run=true and would_change. Exit 0 means the connection is deleted or the preview succeeded; 1 means rejection, declined confirmation or a storage failure; 2 means invalid arguments."
))]
pub(crate) struct DeleteArgs {
    #[doc = "Registered connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
