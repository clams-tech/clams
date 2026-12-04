#![doc = "Finalized native-asset balance histories from one accepted journal generation."]

mod errors;
mod project;
mod read;

pub use errors::BalanceHistoryReadError;
pub use read::PreparedBalanceHistoryRead;

use clams_ledger::{Revision, Timestamp, Zone};
use clams_reports::account_balances::PostingSelection;
use clams_reports::balance_history::{
    BalanceHistoryOptions, BalanceHistorySample, CalendarInterval,
};
use clams_storage_sqlite::api::{JournalIssue, PublishedGeneration, journal::JournalReadLimits};

#[doc = "Calendar and presentation choices for native balances."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct BalanceHistoryRequest {
    #[doc = "First inclusive sample instant, with all supporting prior history included."]
    pub from: Timestamp,
    #[doc = "Final inclusive sample instant."]
    pub to: Timestamp,
    #[doc = "Explicit time zone of calendar boundaries; no environment timezone is read."]
    pub timezone: Zone,
    #[doc = "Local day, Monday week or first-of-month boundaries between the endpoints."]
    pub interval: CalendarInterval,
    #[doc = "Caller-supplied projection options applied independently to each network."]
    pub options: BalanceHistoryOptions,
    #[doc = "Postings that count toward every sample; the default keeps all postings."]
    pub postings: PostingSelection,
    #[doc = "Whole-journal page bounds, applied on every bounded read."]
    pub read_limits: JournalReadLimits,
}

impl BalanceHistoryRequest {
    #[doc = "Creates a balance-history request with default posting selection and read limits."]
    #[must_use]
    pub fn new(
        from: Timestamp,
        to: Timestamp,
        timezone: Zone,
        interval: CalendarInterval,
        options: BalanceHistoryOptions,
    ) -> Self {
        Self {
            from,
            to,
            timezone,
            interval,
            options,
            postings: PostingSelection::default(),
            read_limits: JournalReadLimits::default(),
        }
    }

    #[doc = "Overrides the projection options."]
    #[must_use]
    pub const fn with_options(mut self, options: BalanceHistoryOptions) -> Self {
        self.options = options;
        self
    }

    #[doc = "Overrides the posting selection."]
    #[must_use]
    pub const fn with_postings(mut self, postings: PostingSelection) -> Self {
        self.postings = postings;
        self
    }

    #[doc = "Overrides the per-page journal read bounds."]
    #[must_use]
    pub const fn with_read_limits(mut self, read_limits: JournalReadLimits) -> Self {
        self.read_limits = read_limits;
        self
    }
}

#[doc = "One network's samples certified by successful projector finalization."]
#[non_exhaustive]
#[derive(Debug)]
pub struct NetworkBalanceHistory {
    #[doc = "Retained source network, or unscoped when network authority is absent."]
    pub network: String,
    #[doc = "Inclusive calendar samples in strictly increasing UTC order."]
    pub samples: Vec<BalanceHistorySample>,
}

#[doc = "Finalized calculation receipt; any network or late error returns no receipt."]
#[non_exhaustive]
#[derive(Debug)]
pub struct BalanceHistoryReceipt {
    #[doc = "Independent network sections in lexical network order."]
    pub networks: Vec<NetworkBalanceHistory>,
    #[doc = "Accepted immutable generation selected from the same committed read."]
    pub generation: PublishedGeneration,
    #[doc = "Root revision binding exclusions, overrides and user transfer decisions."]
    pub root_revision: Revision,
    #[doc = "Distinct source journals encountered after the opening through the final cutoff."]
    #[doc = "Includes exclusions and counts each source journal once."]
    pub scanned_journals: u64,
    #[doc = "Excluded source journals among those encountered."]
    pub excluded_journals: u64,
    #[doc = "All retained issues from the pinned book view, including out-of-range issues."]
    pub issues: Vec<JournalIssue>,
    #[doc = "Whether retained issue detail count equals the publication's declared count."]
    pub issue_evidence_complete: bool,
}

#[doc = "External calendar request capacity."]
pub const MAX_HISTORY_SAMPLES: usize = 10_000;

fn check_cancelled(cancellation: &crate::CancellationToken) -> Result<(), BalanceHistoryReadError> {
    if cancellation.is_cancelled() {
        Err(BalanceHistoryReadError::Cancelled)
    } else {
        Ok(())
    }
}
