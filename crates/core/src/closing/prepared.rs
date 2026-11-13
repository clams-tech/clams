#![doc = r" Immutable validated source handoff shared by journal and inventory composition."]
use super::{ClosingAudit, ClosingFailure, ClosingProcessingLimits, ClosingReview};
use crate::prepared::{AuditedOutcome, Preparation, PreparedAudit, PreparedSource};
use clams_journal::channel::ChannelClose;

#[doc = r" Complete checked closing source, independent of account labels and choices."]
pub type PreparedClosing = PreparedSource<ChannelClose, ClosingAudit>;

#[doc = r" Preparation result; no accounts are consulted at this boundary."]
pub type ClosingPreparationDisposition =
    Preparation<PreparedClosing, ClosingReview, ClosingFailure>;

#[doc = r" Retained transaction-local audit plus the atomic preparation disposition."]
pub type ClosingPreparationOutcome = AuditedOutcome<ClosingAudit, ClosingPreparationDisposition>;

impl PreparedAudit for ClosingAudit {
    type Limits = ClosingProcessingLimits;

    fn same_source(&self, other: &Self) -> bool {
        self == other
    }

    fn within_limits(&self, limits: Self::Limits) -> bool {
        super::bounds::within_limits(self, limits)
    }
}
