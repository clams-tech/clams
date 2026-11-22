#![doc = "Normalization of an observation group into a transaction."]
use super::{
    BitcoinGroupError, BitcoinGroupRequest, BitcoinObservationAudit, BitcoinProcessingLimits,
    add_bounded, count_evidence,
};
use super::{
    BitcoinNormalization, BitcoinNormalizationError, BitcoinNormalizationRequest,
    normalize_bitcoin_transaction,
};
use std::num::NonZeroUsize;

pub(super) struct NormalizedGroup {
    pub(super) observations: Vec<clams_journal::bitcoin::TransactionObservation>,
    pub(super) has_incomplete: bool,
    pub(super) has_failures: bool,
}

pub(super) fn incomplete_review(audit: &[BitcoinObservationAudit]) -> super::BitcoinGroupReview {
    for observation in audit {
        if let BitcoinObservationAudit::Incomplete { issues, .. } = observation {
            let ambiguous: Vec<_> = issues
                .iter()
                .filter_map(|issue| {
                    if let super::BitcoinNormalizationIssue::AmbiguousPreviousOutput { outpoint } =
                        issue
                    {
                        Some(*outpoint)
                    } else {
                        None
                    }
                })
                .collect();
            if !ambiguous.is_empty() {
                return super::BitcoinGroupReview::AmbiguousPreviousOutputs(ambiguous);
            }
        }
    }
    super::BitcoinGroupReview::IncompleteEvidence
}

pub(super) fn normalize_group(
    request: BitcoinGroupRequest<'_>,
    requests: &[&BitcoinNormalizationRequest<'_>],
    limits: BitcoinProcessingLimits,
    audit: &mut Vec<BitcoinObservationAudit>,
) -> Result<NormalizedGroup, BitcoinGroupError> {
    let mut observations = Vec::with_capacity(requests.len());
    let mut incomplete = false;
    let mut failed = false;
    let mut retained_evidence = 0;
    for observation_request in requests {
        let source = observation_request.observed.clone();
        let Some(remaining) =
            NonZeroUsize::new(limits.max_evidence_refs.saturating_sub(retained_evidence))
        else {
            return Err(BitcoinGroupError::LimitExceeded {
                limit: "evidence_refs",
                maximum: limits.max_evidence_refs,
            });
        };
        let normalization = limits.normalization.cap_evidence_refs(remaining);
        match normalize_bitcoin_transaction(
            **observation_request,
            request.ownership,
            request.prevouts,
            normalization,
        ) {
            Ok(BitcoinNormalization::Bound {
                observation,
                provenance,
                issues,
            }) => {
                count_evidence(
                    &provenance,
                    &mut retained_evidence,
                    limits.max_evidence_refs,
                )?;
                observations.push(*observation);
                audit.push(BitcoinObservationAudit::Bound {
                    source,
                    provenance,
                    issues,
                });
            }
            Ok(BitcoinNormalization::Incomplete {
                provenance, issues, ..
            }) => {
                count_evidence(
                    &provenance,
                    &mut retained_evidence,
                    limits.max_evidence_refs,
                )?;
                incomplete = true;
                audit.push(BitcoinObservationAudit::Incomplete {
                    source,
                    provenance,
                    issues,
                });
            }
            Err(error) => {
                if let BitcoinNormalizationError::ConflictingPurposes { evidence, .. } = &error {
                    add_bounded(
                        &mut retained_evidence,
                        evidence.len(),
                        limits.max_evidence_refs,
                        "evidence_refs",
                    )?;
                }
                let group_limit = matches!(
                    error,
                    BitcoinNormalizationError::TooManyEvidenceReferences { .. }
                ) && remaining.get() <= limits.normalization.max_evidence_refs();
                failed = true;
                audit.push(BitcoinObservationAudit::Failed { source, error });
                if group_limit {
                    return Err(BitcoinGroupError::LimitExceeded {
                        limit: "evidence_refs",
                        maximum: limits.max_evidence_refs,
                    });
                }
            }
        }
    }
    Ok(NormalizedGroup {
        observations,
        has_incomplete: incomplete,
        has_failures: failed,
    })
}
