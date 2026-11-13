#![doc = r" Review-detail text for Liquid preparation reasons, rendered from typed facts."]

use clams_journal::liquid::LiquidReviewReason;

pub(in crate::projection) const fn ordinary_text(reason: &LiquidReviewReason) -> &'static str {
    match reason {
        LiquidReviewReason::Unconfirmed => "unconfirmed",
        LiquidReviewReason::UnknownOwnership => "unknown ownership",
        LiquidReviewReason::MissingOpening => "missing opening",
        LiquidReviewReason::AllocationRequired => "allocation required",
        LiquidReviewReason::UnbalancedAllocation => "unbalanced allocation",
    }
}
