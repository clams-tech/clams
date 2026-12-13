#![doc = "Durable balance-sheet reads. `EngineRead::balance_sheet` composes the pure balance sheet from the active journal generation using one committed root snapshot for selection, freshness, retained issues and amendments. The caller supplies a validated chart, asset units, an inclusive UTC cutoff and explicit starting-position authority, and keeps the chart, units and opening with an exported report. `prepare_balance_sheet` lets callers build metadata and calculate from one accepted view."]

pub(crate) mod evidence;
pub(crate) mod networks;
mod read;
mod warnings;

pub use read::PreparedBalanceSheetRead;
pub use warnings::{BalanceSheetWarning, BalanceSheetWarningKind};

use crate::{JournalReadError, ProjectionError};
use clams_ledger::{
    Revision, Timestamp,
    balances::{BalanceBasis, BalanceError, BalanceStreamSummary},
};
use clams_reports::{
    account_balances::{AccountBalanceOptions, PostingSelection},
    balance_sheet::{BalanceSheetError, BalanceSheetReport},
};
use clams_storage_sqlite::api::journal::JournalReadLimits;
use clams_storage_sqlite::api::{JournalIssue, PublishedGeneration, StorageError};
use thiserror::Error;

#[doc = r" How connection movements are partitioned into balance-sheet sections."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BalanceSheetGrouping {
    #[doc = r" Combines compatible environment tiers (`bitcoin`, `liquid` and `unscoped` into `mainnet`; `testnet` variants together; `regtest` separately)."]
    #[default]
    Tier,
    #[doc = r" Keeps every retained source network (`bitcoin`, `liquid`, `unscoped`, etc.) in its own section."]
    ByNetwork,
}

#[doc = r" Explicit opening, inclusive cutoff and resource budgets for one report."]
#[doc = r""]
#[doc = r" The opening and already-materialized chart/metadata are caller-authorized"]
#[doc = r" inputs. Source coverage comes exclusively from the selected publication."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct BalanceSheetRequest<'a> {
    #[doc = r" Optional inclusive UTC lower bound for period activity; when set without an opening snapshot, balances reflect movements in `[from, as_of]`."]
    pub from: Option<Timestamp>,
    #[doc = r" Include every whole journal at or before this UTC instant."]
    pub as_of: Timestamp,
    #[doc = r" Known inception, an explicit prior opening, or unknown starting quantities."]
    pub basis: BalanceBasis<'a>,
    #[doc = r" Hierarchy and optional connection alternatives."]
    pub account_options: AccountBalanceOptions,
    #[doc = r" Postings that count toward the report; the default keeps all postings."]
    pub postings: PostingSelection,
    #[doc = r" Per-page whole-journal bounds."]
    pub read_limits: JournalReadLimits,
    #[doc = r" Whether compatible real-money networks are unified into one tier or kept separate per network."]
    pub grouping: BalanceSheetGrouping,
}

impl<'a> BalanceSheetRequest<'a> {
    #[doc = "Creates a balance-sheet request with default posting selection, tier grouping and read limits."]
    #[must_use]
    pub fn new(
        as_of: Timestamp,
        basis: BalanceBasis<'a>,
        account_options: AccountBalanceOptions,
    ) -> Self {
        Self {
            from: None,
            as_of,
            basis,
            account_options,
            postings: PostingSelection::default(),
            read_limits: JournalReadLimits::default(),
            grouping: BalanceSheetGrouping::Tier,
        }
    }

    #[doc = "Restricts accumulated movements to journals at or after `from` (inclusive)."]
    #[must_use]
    pub const fn with_from(mut self, from: Option<Timestamp>) -> Self {
        self.from = from;
        self
    }

    #[doc = "Overrides the hierarchy and connection-breakdown options."]
    #[must_use]
    pub const fn with_account_options(mut self, account_options: AccountBalanceOptions) -> Self {
        self.account_options = account_options;
        self
    }

    #[doc = "Overrides the posting filter."]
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

    #[doc = "Overrides how compatible source networks are grouped into balance-sheet sections."]
    #[must_use]
    pub const fn with_grouping(mut self, grouping: BalanceSheetGrouping) -> Self {
        self.grouping = grouping;
        self
    }
}

#[doc = r" One source network or unified environment tier's independently accumulated balance sheet."]
#[non_exhaustive]
#[derive(Debug)]
pub struct NetworkBalanceSheet {
    #[doc = r" Source network (when single) or environment tier (`mainnet`, `testnet`, `regtest`) when multiple compatible networks are unified."]
    pub network: String,
    #[doc = r" Retained source networks folded into this section, in lexical order."]
    pub included_networks: Vec<String>,
    #[doc = r" Quantities accumulated only from this section's connections."]
    pub report: BalanceSheetReport,
    #[doc = r" Actionable warnings naming wallets with negative balances or partial coverage."]
    pub warnings: Vec<BalanceSheetWarning>,
    #[doc = r" Retained accounting issues attributable to this section's networks (plus unattributed book issues)."]
    pub issues: Vec<JournalIssue>,
}

#[doc = r" A completed report from one immutable generation and committed metadata view."]
#[non_exhaustive]
#[derive(Debug)]
pub struct BalanceSheetReceipt {
    #[doc = r" Exact report quantities and unchanged opening provenance."]
    pub networks: Vec<NetworkBalanceSheet>,
    #[doc = r" Accepted generation selected by this same read snapshot."]
    pub generation: PublishedGeneration,
    #[doc = r" Root revision binding live exclusions and account overrides."]
    pub root_revision: Revision,
    #[doc = r" Successfully finished ledger accumulator counts."]
    pub stream: BalanceStreamSummary,
    #[doc = r" Whole journals encountered through the cutoff, including exclusions."]
    pub scanned_journals: usize,
    #[doc = r" Explicitly excluded whole journals among those encountered."]
    pub excluded_journals: usize,
    #[doc = r" All retained build issues, bounded and copied from the same snapshot."]
    pub issues: Vec<JournalIssue>,
    #[doc = r" Whether the retained issue count equals the declared count."]
    #[doc = r" False preserves a gap in detailed evidence; it is never filled by inference."]
    pub issue_evidence_complete: bool,
}

#[doc = r" Failure leaves the root unchanged and returns no partial report."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum BalanceSheetReadError {
    #[doc = r" Cancellation requested between bounded units of work."]
    #[error("balance sheet calculation cancelled")]
    Cancelled,
    #[doc = r" Publication is absent, stale or inconsistent."]
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    #[doc = r" Generation decoding or query failed."]
    #[error(transparent)]
    Read(#[from] JournalReadError),
    #[doc = r" Root evidence or live override validation failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = r" Exact accumulation, stream ordering or opening validation failed."]
    #[error(transparent)]
    Balance(#[from] BalanceError),
    #[doc = r" Chart/metadata projection, report arithmetic or output bounds failed."]
    #[error(transparent)]
    Report(#[from] BalanceSheetError),
}

fn check_cancelled(cancellation: &crate::CancellationToken) -> Result<(), BalanceSheetReadError> {
    if cancellation.is_cancelled() {
        Err(BalanceSheetReadError::Cancelled)
    } else {
        Ok(())
    }
}
