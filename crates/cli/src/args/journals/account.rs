#![doc = "Arguments for per-journal posting account decisions."]

use super::super::{Args, Subcommand, removal};

#[derive(Args)]
pub(crate) struct JournalAccountArgs {
    #[command(subcommand)]
    pub command: JournalAccountCommand,
}

#[derive(Subcommand)]
pub(crate) enum JournalAccountCommand {
    #[doc = "Report one posting under a live chart account; the original account stays inspectable."]
    #[command(after_help = ACCOUNT_HELP)]
    Set(SetJournalAccountArgs),
    #[doc = "Remove one posting account decision and restore its original account."]
    #[command(after_help = removal::help(ACCOUNT_HELP))]
    Clear(ClearJournalAccountArgs),
}

const ACCOUNT_HELP: &str = "Examples:\n  clams-cli journals account set --journal ID --line LINE --account '<UUID_OR_LABEL>' --dry-run --json\n  clams-cli journals account clear --journal ID --line LINE --yes --json\n\nSelect a journal ID from journals list and a line ID from journals get in a fresh published generation. An account decision affects only the named journal line; it is stored with the journal's retained source event and survives journal rebuilds. These edits do not require journal processing and never alter original postings.\n\nJSON returns the event metadata with status (applied or unchanged) under schema clams.journals-account-set.v1 or clams.journals-account-clear.v1. --dry-run returns the proposed metadata with status=dry_run, dry_run=true and would_change, without writing. Repeated edits report unchanged and do not advance revisions. Results go to stdout; errors go to stderr. Exit 0 means the decision was applied, unchanged or previewed; 1 means invalid values, unavailable/stale journals or a storage failure; 2 means invalid arguments.";

#[derive(Args)]
pub(crate) struct SetJournalAccountArgs {
    #[command(flatten)]
    pub target: JournalLineArgs,
    #[doc = "Live chart account UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub account: String,
    #[doc = "Validate the decision and print the proposed metadata without writing."]
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub(crate) struct ClearJournalAccountArgs {
    #[command(flatten)]
    pub target: JournalLineArgs,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
pub(crate) struct JournalLineArgs {
    #[doc = "Journal ID from journals list."]
    #[arg(long, value_name = "ID")]
    pub journal: String,
    #[doc = "Stable posting line ID from journals get."]
    #[arg(long, value_name = "ID")]
    pub line: String,
}
