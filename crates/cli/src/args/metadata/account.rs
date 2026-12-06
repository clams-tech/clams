#![doc = "Arguments for per-journal and bulk posting account remaps under `clams metadata account`."]

use super::super::{
    Args, Subcommand,
    journals::{ExcludedFilterArg, JournalCriteria},
    removal,
};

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
    #[doc = "Bulk-remap every posting currently in one account to another across filtered journals."]
    #[command(after_help = REMAP_HELP)]
    Remap(Box<RemapAccountArgs>),
}

const ACCOUNT_HELP: &str = "Examples:\n  clams metadata account set ID --line LINE --account '<UUID_OR_LABEL>' --dry-run --json\n  clams metadata account clear ID --line LINE --yes --json\n\nSelect a journal ID and posting line ID from journals list or journals get in a fresh published generation. An account remap affects only the named journal line; it is stored with the journal's source event metadata and survives journal rebuilds. To clear an orphaned account remap after its source was deleted, use `clams metadata clear <EVENT_ID> --account <JOURNAL_ID>=<LINE_ID>` or `--all`.\n\nJSON returns the event metadata with status (applied, unchanged or dry_run) under schema clams.metadata-account-set.v1 or clams.metadata-account-clear.v1. --dry-run returns the proposed metadata with status=dry_run, dry_run=true and would_change without writing. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged or previewed; 1 means invalid values, unavailable/stale journals or a storage failure; 2 means invalid arguments.";

const REMAP_HELP: &str = "Examples:\n  clams metadata account remap --from-account 'Uncategorized Income' --to-account 'Mining Income' --connection miner --dry-run\n  clams metadata account remap --from-account 'Uncategorized Expense' --to-account 'Meals' --tag meals --json\n  clams metadata account remap --from-account 'Uncategorized Income' --to-account 'Consulting' --from 2026-01-01 --to 2027-01-01 --note-contains invoice\n\nFinds every journal matching the filters in the fresh published generation and remaps each posting whose current effective account matches --from-account to --to-account (leaving wallet/asset legs untouched). All remaps are stored in source-event metadata and survive journal rebuilds. Pass --dry-run to preview matched counts without writing.\n\nJSON uses schema clams.metadata-account-remap.v1 with status (applied, unchanged or dry_run), dry_run, would_change, from_account, to_account, matched_journals, matched_postings, matched_events and changed_events. Results go to stdout; errors go to stderr. Exit 0 means applied, unchanged or previewed; 1 means invalid accounts, unavailable/stale journals or a storage failure; 2 means invalid arguments.";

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
pub(crate) struct RemapAccountArgs {
    #[doc = "Current effective account UUID or case-sensitive exact label whose matching postings will be remapped."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub from_account: String,
    #[doc = "Destination live chart account UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub to_account: String,
    #[command(flatten)]
    pub criteria: JournalCriteria,
    #[doc = "Whether to include, exclude or show only excluded journals."]
    #[arg(long, value_enum, default_value_t = ExcludedFilterArg::Exclude)]
    pub excluded: ExcludedFilterArg,
    #[doc = "Preview matching journals, postings and events without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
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
