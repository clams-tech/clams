#![doc = "Arguments for per-journal posting account remaps under `clams metadata account`."]

use super::super::{Args, Subcommand, removal};

#[derive(Args)]
pub(crate) struct AccountArgs {
    #[command(subcommand)]
    pub command: AccountCommand,
}

#[derive(Subcommand)]
pub(crate) enum AccountCommand {
    #[doc = "Report one posting under a live chart account; the original account stays inspectable."]
    #[command(after_help = ACCOUNT_HELP)]
    Set(SetAccountArgs),
    #[doc = "Remove one posting account remap from a live journal and restore its original account."]
    #[command(after_help = removal::help(ACCOUNT_HELP))]
    Clear(ClearAccountArgs),
}

const ACCOUNT_HELP: &str = "Examples:\n  clams metadata account set ID --line LINE --account '<UUID_OR_LABEL>' --dry-run --json\n  clams metadata account clear ID --line LINE --yes --json\n\nSelect a journal ID and posting line ID from journals list or journals get in a fresh published generation. An account remap affects only the named journal line; it is stored with the journal's source event metadata and survives journal rebuilds. To clear an orphaned account remap after its source was deleted, use `clams metadata clear <EVENT_ID> --account <JOURNAL_ID>=<LINE_ID>` or `--all`.\n\nJSON returns the event metadata with status (applied, unchanged or dry_run) under schema clams.metadata-account-set.v1 or clams.metadata-account-clear.v1. --dry-run returns the proposed metadata with status=dry_run, dry_run=true and would_change without writing. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged or previewed; 1 means invalid values, unavailable/stale journals or a storage failure; 2 means invalid arguments.";

#[derive(Args)]
pub(crate) struct SetAccountArgs {
    #[command(flatten)]
    pub target: JournalLineArgs,
    #[doc = "Live chart account UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub account: String,
    #[doc = "Validate the edit and print the proposed metadata without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub(crate) struct ClearAccountArgs {
    #[command(flatten)]
    pub target: JournalLineArgs,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
pub(crate) struct JournalLineArgs {
    #[doc = "Journal ID from journals list."]
    #[arg(value_name = "JOURNAL_ID")]
    pub journal: String,
    #[doc = "Stable posting line ID from journals list or journals get."]
    #[arg(long, value_name = "ID")]
    pub line: String,
}
