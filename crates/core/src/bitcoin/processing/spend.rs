#![doc = r" Snapshot-bound evidence that every input's competing spends were considered."]

use std::collections::{BTreeMap, BTreeSet};

use ::bitcoin::{Network, OutPoint, Transaction, Txid};
use clams_bitcoin::EvidenceRef;

#[doc = r" Checks that every non-coinbase input is uniquely spent in one evidence snapshot."]
#[doc = r""]
#[doc = r" The function performs no I/O and never chooses a winner between competing"]
#[doc = r" transactions. Input sets and candidates may arrive in any order. Review issues,"]
#[doc = r" candidate transactions, and retained provenance are returned canonically."]
#[doc = r" Resource bounds are checked before indexes or canonical result collections are"]
#[doc = r" allocated. This function derives the current transaction ID; callers using it"]
#[doc = r" outside [`super::process_bitcoin_group`] must first enforce an appropriate raw"]
#[doc = r" transaction byte bound."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`BitcoinSpendError`] for mismatched snapshots or networks, exceeded"]
#[doc = r" limits, duplicate or unrelated input sets, or one evidence identity reused for"]
#[doc = r" different candidate transactions within the same input set."]
pub fn check_transaction_spends(
    transaction: &Transaction,
    snapshot: &EvidenceRef,
    network: Network,
    evidence: &BitcoinSpendEvidence,
    limits: BitcoinSpendLimits,
) -> Result<BitcoinSpendCheck, BitcoinSpendError> {
    validate_request_bounds(transaction, snapshot, network, evidence, limits)?;
    if transaction.is_coinbase() {
        return if evidence.sets.is_empty() {
            Ok(BitcoinSpendCheck::Clear)
        } else {
            Err(BitcoinSpendError::CoinbaseInputSets {
                actual: evidence.sets.len(),
            })
        };
    }

    let expected_inputs = unique_transaction_inputs(transaction)?;
    let sets = index_input_sets(evidence, &expected_inputs)?;

    let txid = transaction.compute_txid();
    let mut issues = Vec::new();
    for previous_output in expected_inputs {
        let Some(set) = sets.get(&previous_output) else {
            issues.push(BitcoinSpendIssue::MissingInputSet { previous_output });
            continue;
        };
        let candidates = canonical_candidates(set)?;
        if set.completeness == SpendSetCompleteness::Unknown {
            issues.push(BitcoinSpendIssue::UnknownCompleteness { previous_output });
        }
        if !candidates.contains_key(&txid) {
            issues.push(BitcoinSpendIssue::MissingCurrentTransaction {
                previous_output,
                txid,
            });
        }
        if candidates.keys().any(|candidate| *candidate != txid) {
            issues.push(BitcoinSpendIssue::ConflictingSpends {
                previous_output,
                candidates: candidates
                    .into_iter()
                    .map(|(txid, evidence)| SpendConflictCandidate {
                        txid,
                        evidence: evidence.into_iter().collect(),
                    })
                    .collect(),
            });
        }
    }

    if issues.is_empty() {
        Ok(BitcoinSpendCheck::Clear)
    } else {
        Ok(BitcoinSpendCheck::NeedsReview(issues))
    }
}

fn unique_transaction_inputs(
    transaction: &Transaction,
) -> Result<BTreeSet<OutPoint>, BitcoinSpendError> {
    let mut expected_inputs = BTreeSet::new();
    let mut duplicate_inputs = BTreeSet::new();
    for input in &transaction.input {
        if !expected_inputs.insert(input.previous_output) {
            duplicate_inputs.insert(input.previous_output);
        }
    }
    if let Some(previous_output) = duplicate_inputs.first().copied() {
        return Err(BitcoinSpendError::DuplicateTransactionInput { previous_output });
    }
    Ok(expected_inputs)
}

#[doc = r" Indexes evidence sets by input, rejecting unrelated sets before duplicated ones."]
fn index_input_sets<'a>(
    evidence: &'a BitcoinSpendEvidence,
    expected_inputs: &BTreeSet<OutPoint>,
) -> Result<BTreeMap<OutPoint, &'a InputSpendSet>, BitcoinSpendError> {
    let mut sets = BTreeMap::new();
    let mut duplicate_sets = BTreeSet::new();
    let mut unexpected_sets = BTreeSet::new();
    for set in &evidence.sets {
        if !expected_inputs.contains(&set.outpoint) {
            unexpected_sets.insert(set.outpoint);
            continue;
        }
        if sets.insert(set.outpoint, set).is_some() {
            duplicate_sets.insert(set.outpoint);
        }
    }
    if let Some(previous_output) = unexpected_sets.first().copied() {
        return Err(BitcoinSpendError::UnexpectedInputSet { previous_output });
    }
    if let Some(previous_output) = duplicate_sets.first().copied() {
        return Err(BitcoinSpendError::DuplicateInputSet { previous_output });
    }
    Ok(sets)
}

fn validate_request_bounds(
    transaction: &Transaction,
    snapshot: &EvidenceRef,
    network: Network,
    evidence: &BitcoinSpendEvidence,
    limits: BitcoinSpendLimits,
) -> Result<(), BitcoinSpendError> {
    if evidence.snapshot != *snapshot {
        return Err(BitcoinSpendError::SnapshotMismatch {
            expected: snapshot.clone(),
            actual: evidence.snapshot.clone(),
        });
    }
    if evidence.network != network {
        return Err(BitcoinSpendError::NetworkMismatch {
            expected: network,
            actual: evidence.network,
        });
    }
    if evidence.sets.len() > limits.max_input_sets {
        return Err(BitcoinSpendError::TooManyInputSets {
            actual: evidence.sets.len(),
            maximum: limits.max_input_sets,
        });
    }
    if transaction.input.len() > limits.max_input_sets {
        return Err(BitcoinSpendError::TooManyTransactionInputs {
            actual: transaction.input.len(),
            maximum: limits.max_input_sets,
        });
    }
    validate_evidence_bounds(evidence, limits)
}

fn validate_evidence_bounds(
    evidence: &BitcoinSpendEvidence,
    limits: BitcoinSpendLimits,
) -> Result<(), BitcoinSpendError> {
    if evidence.sets.len() > limits.max_input_sets {
        return Err(BitcoinSpendError::TooManyInputSets {
            actual: evidence.sets.len(),
            maximum: limits.max_input_sets,
        });
    }
    let mut candidate_count = 0_usize;
    for set in &evidence.sets {
        candidate_count = candidate_count.checked_add(set.candidates.len()).ok_or(
            BitcoinSpendError::CandidateCountOverflow {
                maximum: limits.max_candidates,
            },
        )?;
        if candidate_count > limits.max_candidates {
            return Err(BitcoinSpendError::TooManyCandidates {
                actual: candidate_count,
                maximum: limits.max_candidates,
            });
        }
    }
    Ok(())
}

fn canonical_candidates(
    set: &InputSpendSet,
) -> Result<BTreeMap<Txid, BTreeSet<EvidenceRef>>, BitcoinSpendError> {
    let mut by_evidence = BTreeMap::<&EvidenceRef, BTreeSet<Txid>>::new();
    let mut by_txid = BTreeMap::<Txid, BTreeSet<EvidenceRef>>::new();
    for candidate in &set.candidates {
        by_evidence
            .entry(&candidate.evidence)
            .or_default()
            .insert(candidate.txid);
        by_txid
            .entry(candidate.txid)
            .or_default()
            .insert(candidate.evidence.clone());
    }
    let conflict = by_evidence.iter().find_map(|(evidence, txids)| {
        let mut txids = txids.iter().copied();
        Some((evidence, txids.next()?, txids.next()?))
    });
    if let Some((evidence, first, second)) = conflict {
        return Err(BitcoinSpendError::ConflictingEvidence {
            previous_output: set.outpoint,
            evidence: Box::new((*evidence).clone()),
            first,
            second,
        });
    }
    Ok(by_txid)
}


mod active;
mod evidence;
pub use active::{
    ActiveChainSpendAssertion, ActiveChainSpendError, ActiveChainSpendOutcome,
    ActiveChainSpendRequest, SelectedActiveChainSpends, prepare_active_chain_spends,
};
pub use evidence::{
    BitcoinSpendEvidence, BitcoinSpendLimits, InputSpendSet, SpendCandidate, SpendSetCompleteness,
};
mod outcomes;
pub use outcomes::{
    BitcoinSpendCheck, BitcoinSpendError, BitcoinSpendIssue, SpendConflictCandidate,
};
