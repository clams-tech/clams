#![doc = r" Arguments of the journals commands."]

use super::{Args, Subcommand};

mod account;
mod issues;
mod read;
mod transfer;

pub(crate) use account::{JournalAccountArgs, JournalAccountCommand};
pub(crate) use issues::{IssueIdArgs, IssueListArgs, IssuesArgs, IssuesCommand, ResolveIssueArgs};
pub(crate) use read::{JournalFilters, JournalGetArgs, JournalListArgs};
pub(crate) use transfer::{TransferArgs, TransferCommand};

#[derive(Subcommand)]
pub(crate) enum JournalsCommand {
    #[doc = "Assert, list and delete user transfer correspondences."]
    Transfer(TransferArgs),
    #[doc = "Set or clear a report-time account decision for one posting line."]
    Account(JournalAccountArgs),
    #[doc = "Browse whole journals with live source-event tags, notes and account decisions."]
    List(JournalListArgs),
    #[doc = "Inspect a journal's original postings, effective accounts and event metadata."]
    Get(JournalGetArgs),
    #[doc = "Count matching journals, grouped by source kind and posting connection."]
    #[command(
        after_help = "Example:\n  clams-cli journals count --tag business --json\n\nUses the same whole-journal filters as journals list, including effective accounts and live event tags and notes. Reads the fresh published generation offline, including excluded events for inspection. Counts are exact, with no page cursor. Connection groups can overlap for journals posting to several connections; do not add them to obtain the distinct total. JSON uses schema clams.journals-count.v1 with the distinct total and by_connection_kind, grouped by posting connection and journal kind. Results go to stdout; errors go to stderr. Exit 0 includes no matches, 1 means invalid values or unavailable/stale journals, and 2 means invalid arguments."
    )]
    Count(JournalFilters),
    #[doc = r" Process all retained source data into one journal generation."]
    Process(ProcessArgs),
    #[doc = r" List and inspect retained journal processing issues."]
    Issues(IssuesArgs),
}

#[derive(Args)]
#[command(after_help = "Examples:
  clams-cli journals process
  clams-cli journals process --full
  clams-cli journals process --json

Processes every eligible retained source in the root without network access and publishes one journal generation. Asset identity, ownership and source policy come from stored configuration. Sources that require review remain explicit in the processing receipt. When nothing changed since the current generation the command reports it as unchanged and writes nothing; --full rebuilds every journal regardless.

Exit 0 means processing completed. Accounting issues, unfinished syncs or partial source history can still remain. With --json, the receipt uses schema clams.journals-process.v1; check issue_count, unfinished_sync_count and each source's status and coverage in sources; --plain prints the same fields as key/value lines (sources.0.status). Run clams-cli journals issues list to inspect accounting issues.")]
pub(crate) struct ProcessArgs {
    #[doc = r" Rebuild every journal even when nothing changed since the current generation."]
    #[arg(long)]
    pub full: bool,
}
