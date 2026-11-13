#![doc = "Validation and merging of input and output purposes across Bitcoin evidence."]
use super::{
    BitcoinNormalizationError, BitcoinNormalizationLimits, BitcoinNormalizationRequest,
    InputPurposeClaim, OutputPurposeClaim, PurposeConflictTarget,
};
use ::bitcoin::OutPoint;
use clams_bitcoin::EvidenceRef;
use clams_journal::bitcoin::{InputPurpose, OutputPurpose};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn validate_initial_bounds(
    request: &BitcoinNormalizationRequest<'_>,
    limits: BitcoinNormalizationLimits,
) -> Result<(), BitcoinNormalizationError> {
    let size = request.transaction.total_size();
    if size > limits.transaction_bytes {
        return Err(BitcoinNormalizationError::TransactionTooLarge {
            actual: size,
            maximum: limits.transaction_bytes,
        });
    }
    let count = request
        .input_purposes
        .len()
        .saturating_add(request.output_purposes.len());
    if count > limits.purpose_claims {
        return Err(BitcoinNormalizationError::TooManyPurposeClaims {
            actual: count,
            maximum: limits.purpose_claims,
        });
    }
    Ok(())
}

pub(super) fn validate_purpose_targets(
    request: &BitcoinNormalizationRequest<'_>,
    inputs: &BTreeSet<OutPoint>,
    output_count: usize,
) -> Result<(), BitcoinNormalizationError> {
    if request.transaction.is_coinbase() && !request.input_purposes.is_empty() {
        return Err(BitcoinNormalizationError::CoinbaseInputPurposeClaim);
    }
    for claim in request.input_purposes {
        if !inputs.contains(&claim.previous_output) {
            return Err(BitcoinNormalizationError::UnknownInputPurposeTarget {
                previous_output: claim.previous_output,
            });
        }
    }
    for claim in request.output_purposes {
        if usize::try_from(claim.vout)? >= output_count {
            return Err(BitcoinNormalizationError::UnknownOutputPurposeTarget { vout: claim.vout });
        }
    }
    Ok(())
}

pub(super) fn merge_input_purposes(
    claims: &[InputPurposeClaim],
    evidence_count: &mut usize,
    maximum: usize,
) -> Result<BTreeMap<OutPoint, (InputPurpose, Vec<EvidenceRef>)>, BitcoinNormalizationError> {
    merge_purposes(
        claims
            .iter()
            .map(|claim| (claim.previous_output, claim.purpose, &claim.evidence)),
        InputPurpose::Unknown,
        PurposeConflictTarget::Input,
        evidence_count,
        maximum,
    )
}

pub(super) fn merge_output_purposes(
    claims: &[OutputPurposeClaim],
    evidence_count: &mut usize,
    maximum: usize,
) -> Result<BTreeMap<u32, (OutputPurpose, Vec<EvidenceRef>)>, BitcoinNormalizationError> {
    merge_purposes(
        claims
            .iter()
            .map(|claim| (claim.vout, claim.purpose, &claim.evidence)),
        OutputPurpose::Unknown,
        PurposeConflictTarget::Output,
        evidence_count,
        maximum,
    )
}

pub(super) struct PurposeEvidence<'a, P> {
    pub(super) resolved: P,
    pub(super) conflict: bool,
    pub(super) evidence: BTreeSet<&'a EvidenceRef>,
}

pub(super) fn merge_purposes<'a, K, P, I, F>(
    claims: I,
    unknown: P,
    conflict_target: F,
    evidence_count: &mut usize,
    maximum: usize,
) -> Result<BTreeMap<K, (P, Vec<EvidenceRef>)>, BitcoinNormalizationError>
where
    K: Copy + Ord,
    P: Copy + Eq,
    I: IntoIterator<Item = (K, P, &'a EvidenceRef)>,
    F: Fn(K) -> PurposeConflictTarget,
{
    let mut grouped = BTreeMap::<K, PurposeEvidence<'a, P>>::new();
    for (target, purpose, evidence) in claims {
        let group = grouped.entry(target).or_insert_with(|| PurposeEvidence {
            resolved: unknown,
            conflict: false,
            evidence: BTreeSet::new(),
        });
        if !group.evidence.contains(evidence) {
            if *evidence_count >= maximum {
                return Err(BitcoinNormalizationError::TooManyEvidenceReferences { maximum });
            }
            group.evidence.insert(evidence);
            *evidence_count = evidence_count.saturating_add(1);
        }
        if purpose != unknown {
            if group.resolved != unknown && group.resolved != purpose {
                group.conflict = true;
            } else {
                group.resolved = purpose;
            }
        }
    }
    let mut merged = BTreeMap::new();
    for (target, group) in grouped {
        let evidence = group.evidence.into_iter().cloned().collect();
        if group.conflict {
            return Err(BitcoinNormalizationError::ConflictingPurposes {
                target: conflict_target(target),
                evidence,
            });
        }
        merged.insert(target, (group.resolved, evidence));
    }
    Ok(merged)
}
