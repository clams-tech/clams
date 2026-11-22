#![doc = "Conversion of previous-output errors into normalization issues."]
use super::BitcoinNormalizationIssue;
use clams_bitcoin::{EvidenceRef, PrevoutError};

pub(super) fn prevout_issue(error: PrevoutError) -> (BitcoinNormalizationIssue, Vec<EvidenceRef>) {
    match error {
        PrevoutError::MissingOutput { outpoint } => (
            BitcoinNormalizationIssue::MissingPreviousOutput { outpoint },
            Vec::new(),
        ),
        PrevoutError::AmbiguousOutput { outpoint, evidence } => (
            BitcoinNormalizationIssue::AmbiguousPreviousOutput { outpoint },
            evidence,
        ),
        PrevoutError::OutputIndexOutOfBounds {
            outpoint,
            output_count,
            evidence,
        } => (
            BitcoinNormalizationIssue::PreviousOutputIndexOutOfBounds {
                outpoint,
                output_count,
            },
            evidence,
        ),
    }
}
