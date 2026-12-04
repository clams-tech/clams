#![doc = "Conversion of previous-output errors into normalization issues."]
use super::{BitcoinNormalizationError, BitcoinNormalizationIssue};
use clams_bitcoin::{EvidenceRef, PrevoutError};

pub(super) fn prevout_issue(
    error: PrevoutError,
) -> Result<(BitcoinNormalizationIssue, Vec<EvidenceRef>), BitcoinNormalizationError> {
    match error {
        PrevoutError::MissingOutput { outpoint } => Ok((
            BitcoinNormalizationIssue::MissingPreviousOutput { outpoint },
            Vec::new(),
        )),
        PrevoutError::AmbiguousOutput { outpoint, evidence } => Ok((
            BitcoinNormalizationIssue::AmbiguousPreviousOutput { outpoint },
            evidence,
        )),
        PrevoutError::OutputIndexOutOfBounds {
            outpoint,
            output_count,
            evidence,
        } => Ok((
            BitcoinNormalizationIssue::PreviousOutputIndexOutOfBounds {
                outpoint,
                output_count,
            },
            evidence,
        )),
        other => Err(BitcoinNormalizationError::Prevout(other)),
    }
}
