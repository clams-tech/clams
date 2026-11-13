#![doc = "Channel close dispositions, review reasons and failures."]
use crate::prepared::Disposition;
use clams_journal::{
    JournalEnvelope,
    channel::{ChannelReviewReason, ChannelSkipReason},
};

#[doc = r" Atomic accounting disposition; reviews and failures contain no journals."]
#[derive(Debug)]
pub enum CloseDisposition {
    #[doc = r" Entire close mapped through channel accounting; do not also post ordinary Bitcoin."]
    Posted(Vec<JournalEnvelope>),
    #[doc = r" Positively established absence of owned value."]
    Skipped(ChannelSkipReason),
    #[doc = r" Evidence is insufficient for posting."]
    NeedsReview(CloseReview),
    #[doc = r" Invalid bindings, bounded inputs or accounting configuration."]
    Failed(CloseFailure),
}

#[doc = r" Unresolved processing stage, detailed in the accompanying audit."]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum CloseReview {
    #[doc = r" Protocol or final-state evidence cannot establish a supported close."]
    Protocol,
    #[doc = r" Ownership or purpose remains unresolved."]
    IncompleteBitcoin,
    #[doc = r" Participant ownership remains unknown."]
    Ownership,
    #[doc = r" Spend uniqueness is not established."]
    Spends,
    #[doc = r" Existing journal lifecycle validation requires review."]
    Accounting(ChannelReviewReason),
}

#[doc = r" Typed composition failure."]
#[derive(Debug, thiserror::Error)]
pub enum CloseFailure {
    #[doc = r" Submitted evidence exceeds processing limits."]
    #[error("closing input bound exceeded")]
    Limit,
    #[doc = r" Requested network disagrees with evidence."]
    #[error("closing evidence network mismatch")]
    Network,
    #[doc = r" Native, participant, or protocol bindings conflict."]
    #[error("closing evidence binding mismatch")]
    Binding,
    #[doc = r" Bitcoin previous-transaction inventory failed."]
    #[error(transparent)]
    Inventory(#[from] clams_bitcoin::InventoryError),
    #[doc = r" Canonical source namespace does not support the requested network."]
    #[error("unsupported closing canonical network")]
    UnsupportedNetwork,
    #[doc = r" Source transaction identity construction failed."]
    #[error(transparent)]
    SourceIdentity(#[from] clams_source::IdentityError),
    #[doc = r" Journal origin construction failed."]
    #[error(transparent)]
    Origin(#[from] clams_journal::JournalOriginError),
    #[doc = r" Bitcoin normalization failed."]
    #[error(transparent)]
    Bitcoin(#[from] crate::bitcoin::BitcoinNormalizationError),
    #[doc = r" Observation reconciliation failed."]
    #[error(transparent)]
    Reconcile(#[from] clams_journal::bitcoin::ReconcileError),
    #[doc = r" Spend evidence is malformed."]
    #[error(transparent)]
    Spend(#[from] crate::bitcoin::processing::BitcoinSpendError),
    #[doc = r" Channel facts are inconsistent."]
    #[error(transparent)]
    Facts(#[from] clams_journal::channel::LifecycleFactsError),
    #[doc = r" Channel planning failed."]
    #[error(transparent)]
    Plan(#[from] clams_journal::channel::ChannelPlanError),
    #[doc = r" Account mapping failed."]
    #[error(transparent)]
    Journal(#[from] clams_journal::JournalizeError),
    #[doc = r" Channel identity is invalid."]
    #[error(transparent)]
    Identity(#[from] clams_journal::channel::ChannelIdError),
    #[doc = r" A submitted index does not fit this platform's address space."]
    #[error(transparent)]
    InputIndex(#[from] std::num::TryFromIntError),
}

impl From<ChannelReviewReason> for CloseReview {
    fn from(reason: ChannelReviewReason) -> Self {
        Self::Accounting(reason)
    }
}

impl Disposition<CloseReview, CloseFailure> for CloseDisposition {
    fn posted(journals: Vec<JournalEnvelope>) -> Self {
        Self::Posted(journals)
    }

    fn skipped(reason: ChannelSkipReason) -> Self {
        Self::Skipped(reason)
    }

    fn needs_review(reason: CloseReview) -> Self {
        Self::NeedsReview(reason)
    }

    fn failed(error: CloseFailure) -> Self {
        Self::Failed(error)
    }
}
