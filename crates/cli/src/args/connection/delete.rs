#![doc = "Arguments and consequences for deleting a local connection and its source archive."]

use super::super::{Args, removal};

#[derive(Args)]
#[command(after_help = removal::help(
    "Examples:\n  clams connection delete \"My Wallet\" --dry-run --json\n  clams connection delete \"My Wallet\" --yes --json\n\nDeletes the connection's archive rows (including imported statements), saved credentials, connection policy and source claims in one transaction. A plugin connection with a saved credential first asks its plugin to revoke it at the server; when that fails, the connection is still deleted and the result says so. Saved event metadata (notes, tags, exclusions, rates, tax treatments and account remaps) is always kept; inspect orphaned metadata with `clams metadata list --orphaned` after `clams journals process`. Run journals process next; reports reject the stale generation until it is refreshed. Repeating deletion requires the same confirmation and leaves the book unchanged.\n\nResults go to stdout; prompts, impact notices and errors go to stderr. JSON uses schema clams.connection-delete.v1."
))]
pub(crate) struct DeleteArgs {
    #[doc = "Registered connection UUID or label."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
