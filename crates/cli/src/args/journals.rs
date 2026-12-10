#![doc = r" Arguments of the journals commands."]

use super::{Args, Subcommand};

mod issues;
mod read;
mod transfer;

pub(crate) use issues::{IssueIdArgs, IssueListArgs, IssuesArgs, IssuesCommand, ResolveIssueArgs};
pub(crate) use read::{
    ExcludedFilterArg, JournalCriteria, JournalFilters, JournalGetArgs, JournalListArgs,
    JournalOrderArg,
};
pub(crate) use transfer::{TransferArgs, TransferCommand, TransferSuggestArgs};

#[derive(Subcommand)]
pub(crate) enum JournalsCommand {
    #[doc = "Suggest, assert, list and delete user transfer correspondences."]
    Transfer(TransferArgs),
    #[doc = "Browse whole journals (or count matches with --count) with live event metadata and account remaps."]
    List(Box<JournalListArgs>),
    #[doc = "Inspect a journal's original postings, effective accounts and event metadata."]
    Get(JournalGetArgs),
    #[doc = r" Process all retained source data into one journal generation."]
    Process(ProcessArgs),
    #[doc = r" List and inspect retained journal processing issues."]
    Issues(IssuesArgs),
}

impl JournalsCommand {
    #[doc = "Whether the selected journals command opted into reading a stale generation."]
    pub(crate) const fn allow_stale(&self) -> bool {
        match self {
            Self::List(args) => args.allow_stale,
            Self::Get(args) => args.allow_stale,
            Self::Transfer(_) | Self::Process(_) | Self::Issues(_) => false,
        }
    }
}

#[derive(Args)]
#[command(after_help = "Examples:
  clams journals process
  clams journals process --full
  clams journals process --json

Processes every eligible retained source in the root without network access and publishes one journal generation. Asset identity, ownership and source policy come from stored configuration. Sources that require review remain explicit in the processing receipt. When nothing changed since the current generation the command reports it as unchanged and writes nothing; --full rebuilds every journal regardless.

Exit 0 means processing completed. Accounting issues, unfinished syncs or partial source history can still remain. With --json, the receipt uses schema clams.journals-process.v1; check issue_count, unfinished_sync_count and each source's status and coverage in sources; --plain prints the same fields as key/value lines (sources.0.status). Run clams journals issues list to inspect accounting issues.")]
pub(crate) struct ProcessArgs {
    #[doc = r" Rebuild every journal even when nothing changed since the current generation."]
    #[arg(long)]
    pub full: bool,
}
