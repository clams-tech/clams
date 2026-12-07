#![doc = r" Arguments of the journal issues commands."]

use clams_engine::api::JournalIssueKind;
use clap::ValueEnum;

use super::super::{Args, Subcommand};

mod resolve;
pub(crate) use resolve::ResolveIssueArgs;

#[doc = r" Inspection and resolution of journal issues."]
#[derive(Args)]
pub(crate) struct IssuesArgs {
    #[command(subcommand)]
    pub command: IssuesCommand,
}

#[doc = r" Journal issue operations over the active published generation."]
#[derive(Subcommand)]
pub(crate) enum IssuesCommand {
    #[doc = "Patch one connection-policy choice for a retained accounting issue with exactly one remedy flag."]
    Resolve(ResolveIssueArgs),
    #[doc = r" List one page of issues in the active generation."]
    List(IssueListArgs),
    #[doc = r" Get one exact issue from the active generation."]
    Get(IssueIdArgs),
}

#[doc = r" Stable page bound and continuation."]
#[derive(Args)]
#[command(after_help = "Examples:
  clams journals issues list
  clams journals issues list --limit 50 --json
  clams journals issues list --cursor '<next>' --json
  clams journals issues list --connection 'My node' --kind needs-review --json

Lists issues from the fresh published journal generation. Requires an existing book with a fresh generation; a missing book or stale generation fails with exit 1 and names the recovery command. Each row includes its exact ID, kind, a reason summary and its connection label when known. JSON uses schema clams.journals-issues-list.v1 and adds reason, event_id, connection_id and connection_label to each issue; unknown connections or labels are null. A non-null event_id can be used with `clams metadata set`; null means no stable metadata target is exposed. --connection keeps issues whose retained source facts identify that connection (UUID or exact label); --kind keeps one issue kind. Both apply before paging, so every page but the last is full; keep the same filters when continuing. Pass the opaque next token to --cursor to continue. A null next means there are no more issues. Run journals process after changing source data or accounting choices to refresh the issue list.")]
pub(crate) struct IssueListArgs {
    #[doc = "Keep issues of this connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Keep issues of this kind."]
    #[arg(long, value_enum, value_name = "KIND")]
    pub kind: Option<IssueKind>,
    #[doc = r" Maximum issues returned in this page, from 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub limit: u32,
    #[doc = r" JSON continuation returned by the preceding page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[doc = "The issue kinds accepted by `journals issues list --kind`."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum IssueKind {
    #[doc = "An imported statement event needs review."]
    StatementReview,
    #[doc = "A source unit was skipped."]
    Skipped,
    #[doc = "A source unit needs an accounting decision."]
    NeedsReview,
    #[doc = "A Liquid unit lacks evidence."]
    LiquidNeedsEvidence,
    #[doc = "A Liquid unit needs an account decision."]
    LiquidAccountReview,
    #[doc = "A Liquid unit needs review."]
    LiquidNeedsReview,
    #[doc = "A managed-balance source event needs review."]
    ManagedBalanceReview,
    #[doc = "A source unit failed to journalize."]
    Failed,
}

impl From<IssueKind> for JournalIssueKind {
    fn from(kind: IssueKind) -> Self {
        match kind {
            IssueKind::StatementReview => Self::StatementReview,
            IssueKind::Skipped => Self::Skipped,
            IssueKind::NeedsReview => Self::NeedsReview,
            IssueKind::LiquidNeedsEvidence => Self::LiquidNeedsEvidence,
            IssueKind::LiquidAccountReview => Self::LiquidAccountReview,
            IssueKind::LiquidNeedsReview => Self::LiquidNeedsReview,
            IssueKind::ManagedBalanceReview => Self::ManagedBalanceReview,
            IssueKind::Failed => Self::Failed,
        }
    }
}

#[doc = r" One persisted issue identity."]
#[derive(Args)]
#[command(after_help = "Examples:
  clams journals issues get '<ISSUE_ID>'
  clams journals issues get '<ISSUE_ID>' --json
  clams journals issues get '<ISSUE_ID>' --root ./book

Copy an exact ISSUE_ID from clams journals issues list. Reads the latest published generation without network access. Requires an existing book; a missing book fails with exit 1 and is not created. Results go to stdout; errors go to stderr. JSON uses schema clams.journals-issues-get.v1 with generation, issue (id, kind, reason, event_id, connection_id and connection_label), and source-specific detail. A Bitcoin outcome detail has kind, disposition, txid, origin, reasons, spend_issues and journal_ids. Unknown connections or labels are null. A non-null event_id can be used with `clams metadata set`; null means no stable metadata target is exposed. Text includes the readable reason and connection label, or its ID when the label is unknown.

The resolutions array names the journals issues resolve remedy flags, without their leading --, that the issue offers (owned, purpose, complete, spend-set or allocation); text prints each with its value syntax. An empty array means this issue needs source facts or configuration rather than a policy choice.

Exit 0 means the issue was found; exit 1 means the lookup failed, including no published generation or an unknown ID; exit 2 means invalid command arguments. Run journals process after changing source data or accounting choices to refresh the published issues.")]
pub(crate) struct IssueIdArgs {
    #[doc = r" Exact issue ID from `journals issues list`."]
    #[arg(value_name = "ISSUE_ID")]
    pub issue_id: String,
}
