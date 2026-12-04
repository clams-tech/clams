#![doc = r" The journal issue record read for review."]

use super::{Deserialize, Serialize};

#[doc = r" One accounting unknown the stored journals could not resolve, with its encoded reason."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct JournalIssue {
    #[doc = r" Stable issue identity."]
    pub id: String,
    #[doc = "Retained source event that can carry annotations when its source identity is stable."]
    pub event_id: Option<clams_source::EventId>,
    #[doc = r" Safe machine-readable issue kind."]
    pub kind: String,
    #[doc = "Connection identified by the issue's retained source facts, when known."]
    #[serde(skip)]
    pub connection_id: Option<clams_ledger::ConnectionId>,
    #[doc = "Retained statement producer, when the issue names an imported statement event."]
    #[serde(skip)]
    pub statement_source: Option<String>,
    #[doc = r" Safe encoded detail."]
    pub bytes: Vec<u8>,
}

#[doc = r" The machine-readable kinds a stored journal issue can have."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JournalIssueKind {
    #[doc = r" An imported statement event needs review."]
    StatementReview,
    #[doc = r" A source unit was skipped."]
    Skipped,
    #[doc = r" A source unit needs an accounting decision."]
    NeedsReview,
    #[doc = r" A Liquid unit lacks evidence."]
    LiquidNeedsEvidence,
    #[doc = r" A Liquid unit needs an account decision."]
    LiquidAccountReview,
    #[doc = r" A Liquid unit needs review."]
    LiquidNeedsReview,
    #[doc = r" A managed-balance activity has an accounting unknown."]
    ManagedBalanceReview,
    #[doc = r" A source unit failed to journalize."]
    Failed,
}

impl JournalIssueKind {
    #[doc = r" The kind text stored issues report in `JournalIssue::kind`."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StatementReview => "statement-review",
            Self::Skipped => "skipped",
            Self::NeedsReview => "needs_review",
            Self::LiquidNeedsEvidence => "liquid_needs_evidence",
            Self::LiquidAccountReview => "liquid_account_review",
            Self::LiquidNeedsReview => "liquid_needs_review",
            Self::ManagedBalanceReview => "managed_balance_review",
            Self::Failed => "failed",
        }
    }
}

#[doc = r" Restricts an issue page before paging; every absent filter keeps all issues."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct JournalIssueFilter {
    #[doc = r" Keep issues whose retained source facts identify this connection."]
    pub connection: Option<clams_ledger::ConnectionId>,
    #[doc = r" Keep issues of this kind."]
    pub kind: Option<JournalIssueKind>,
}
