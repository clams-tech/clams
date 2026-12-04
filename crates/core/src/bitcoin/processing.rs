#![doc = r" Bounded processing of complete transaction groups from one evidence snapshot."]
#![doc = r""]
#![doc = r" Callers sort/group observations and load a transaction's ownership, previous"]
#![doc = r" transactions, and complete input spend sets from the same immutable snapshot."]
#![doc = r" Each call returns one owned outcome, which can be persisted before loading the"]
#![doc = r" next group. No full-history transaction, spend, journal, or issue index is kept"]
#![doc = r" here. Source pagination, snapshot storage, external sorting, backpressure, and"]
#![doc = r" durable publication belong to the caller."]

mod spend;

pub use spend::{
    ActiveChainSpendAssertion, ActiveChainSpendError, ActiveChainSpendOutcome,
    ActiveChainSpendRequest, BitcoinSpendCheck, BitcoinSpendError, BitcoinSpendEvidence,
    BitcoinSpendIssue, BitcoinSpendLimits, InputSpendSet, SelectedActiveChainSpends,
    SpendCandidate, SpendConflictCandidate, SpendSetCompleteness, check_transaction_spends,
    prepare_active_chain_spends,
};

use bitcoin::Txid;
use clams_bitcoin::{EvidenceRef, OwnershipIndex, PrevoutInventory};
use clams_journal::{
    JournalPlan, JournalizeError, apply_account_rules,
    bitcoin::{PlanOutcome, SkipReason, plan_bitcoin_transaction},
    bitcoin::{ReconcileError, ResolvedBitcoinTransaction, ReviewReason, reconcile_observations},
    rules::AccountRules,
};
use clams_ledger::AssetId;

use super::{
    BitcoinNormalization, BitcoinNormalizationError, BitcoinNormalizationIssue,
    BitcoinNormalizationLimits, BitcoinNormalizationProvenance, BitcoinNormalizationRequest,
    normalize_bitcoin_transaction,
};

#[doc = r" Borrowed, complete observations and bounded supporting evidence for one txid."]
#[doc = r""]
#[doc = r" All data must refer to the supplied processing scope's immutable snapshot."]
#[doc = r" The ownership index may contain only claims relevant to this group, but must"]
#[doc = r" retain the scope's entire source-to-wallet mapping. Missing claims are never"]
#[doc = r" authoritative negative ownership evidence. The previous-transaction inventory"]
#[doc = r" likewise needs only this group's previous transactions and their observations."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct BitcoinGroupRequest<'a> {
    txid: Txid,
    observations: &'a [BitcoinNormalizationRequest<'a>],
    ownership: &'a OwnershipIndex,
    prevouts: &'a PrevoutInventory<'a>,
    spends: &'a BitcoinSpendEvidence,
}

impl<'a> BitcoinGroupRequest<'a> {
    #[doc = r" Borrows one group without allocating or validating it."]
    #[must_use]
    pub const fn new(
        txid: Txid,
        observations: &'a [BitcoinNormalizationRequest<'a>],
        ownership: &'a OwnershipIndex,
        prevouts: &'a PrevoutInventory<'a>,
        spends: &'a BitcoinSpendEvidence,
    ) -> Self {
        Self {
            txid,
            observations,
            ownership,
            prevouts,
            spends,
        }
    }
}

#[doc = r" Normalization diagnostics for one unique source observation."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitcoinObservationAudit {
    #[doc = r" Values were transaction-bound; remaining gaps are interpreted by the planner."]
    Bound {
        #[doc = r" Original observing record, independent of logical wallet identity."]
        source: EvidenceRef,
        #[doc = r" Supporting claims retained for audit."]
        provenance: BitcoinNormalizationProvenance,
        #[doc = r" Evidence gaps, some of which may have no monetary effect."]
        issues: Vec<BitcoinNormalizationIssue>,
    },
    #[doc = r" Monetary facts could not be bound; the whole transaction requires review."]
    Incomplete {
        #[doc = r" Original observing record."]
        source: EvidenceRef,
        #[doc = r" Supporting claims retained even for incomplete normalization."]
        provenance: BitcoinNormalizationProvenance,
        #[doc = r" Missing or contradictory evidence."]
        issues: Vec<BitcoinNormalizationIssue>,
    },
    #[doc = r" Invalid facts or claims prevented normalization."]
    Failed {
        #[doc = r" Original observing record."]
        source: EvidenceRef,
        #[doc = r" Typed failure, retained without converting it to an unexplained skip."]
        error: BitcoinNormalizationError,
    },
}

#[doc = r" An unresolved transaction whose source identity remains present."]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum BitcoinGroupReview {
    #[doc = r" At least one observation could not be transaction-bound; see observation audits."]
    IncompleteEvidence,
    #[doc = "The supplied spent outputs leave the values or locking scripts of these inputs ambiguous."]
    AmbiguousPreviousOutputs(Vec<bitcoin::OutPoint>),
    #[doc = r" Sources disagree about the transaction's facts."]
    Reconciliation(ReconcileError),
    #[doc = r" Spend lookups are incomplete or contain competing transactions."]
    Spends,
    #[doc = r" The existing accounting planner requires additional evidence or another planner."]
    Accounting(ReviewReason),
    #[doc = r" One source withdrew the exact confirmation another source still asserts."]
    ConflictingConfirmationRetraction {
        #[doc = r" Immutable records withdrawing a confirmation asserted elsewhere in the group."]
        retracted: Vec<EvidenceRef>,
        #[doc = r" Immutable records still asserting one of those withdrawn confirmations."]
        confirmed: Vec<EvidenceRef>,
    },
}

#[doc = r" Owned audit handoff retaining identity when accounting is consumed separately."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitcoinGroupAudit {
    #[doc = r" Exact immutable processing scope, shared without copying every wallet."]
    pub scope: BitcoinProcessingScope,
    #[doc = r" Transaction group identity, including failed and skipped groups."]
    pub txid: Txid,
    #[doc = r" Total submitted observations, including exact repeats."]
    pub submitted_observations: usize,
    #[doc = r" Canonical unique input record references; empty if the observation bound failed."]
    pub source_records: Vec<EvidenceRef>,
    #[doc = r" Every completed normalization result, in source-reference order."]
    pub observations: Vec<BitcoinObservationAudit>,
    #[doc = r" Independently retained spend result, when the group structure allowed checking."]
    pub spend_check: Option<Result<BitcoinSpendCheck, BitcoinSpendError>>,
    #[doc = r" Exact reconciled facts after normalization and a clear spend check."]
    #[doc = r" Accounting review or failure remains independently recorded in the disposition."]
    pub resolved_transaction: Option<ResolvedBitcoinTransaction>,
}

#[doc = r" Account-independent result of the shared Bitcoin group preparation."]
#[doc = r""]
#[doc = r" This remains crate-private so callers cannot manufacture an ordinary"]
#[doc = r" capability from a low-level group result without the transaction router."]
pub(crate) enum BitcoinGroupPreparationDisposition {
    #[doc = r" The common planner produced one immutable account-independent plan."]
    Planned(JournalPlan),
    #[doc = r" The planner proved that no journal is needed."]
    Skipped(SkipReason),
    #[doc = r" Facts require a different or later accounting route."]
    NeedsReview(BitcoinGroupReview),
    #[doc = r" Preparation failed after retaining its audit."]
    Failed(BitcoinGroupFailure),
}

#[doc = r" Retained audit and account-independent result used by ordinary and peg"]
#[doc = r" preparation. The plan is only populated after all shared validation ran."]
pub(crate) struct BitcoinGroupPreparation {
    pub(crate) audit: BitcoinGroupAudit,
    pub(crate) disposition: BitcoinGroupPreparationDisposition,
}

#[doc = r" Processes all observations for one transaction, without I/O or history-sized state."]
#[doc = r""]
#[doc = r" Invalid, incomplete, and conflicting inputs return explicit dispositions."]
#[doc = r" Nothing is silently omitted, including a failure with a known transaction ID."]
#[doc = r" All input collections must also be bounded by their parser/loader before this"]
#[doc = r" function is called. Output order is group identity order, not journal time:"]
#[doc = r" a caller preparing chronological reports may need an external sort."]
pub fn process_bitcoin_group(
    scope: &BitcoinProcessingScope,
    request: BitcoinGroupRequest<'_>,
    asset: AssetId,
    rules: &AccountRules,
    limits: BitcoinProcessingLimits,
) -> BitcoinGroupOutcome {
    map_prepared_bitcoin_group(prepare_bitcoin_group(scope, request, asset, limits), rules)
}

#[doc = r" Performs shared validation, normalization, reconciliation, spend checking,"]
#[doc = r" and account-independent Bitcoin planning exactly once."]
pub(crate) fn prepare_bitcoin_group(
    scope: &BitcoinProcessingScope,
    request: BitcoinGroupRequest<'_>,
    asset: AssetId,
    limits: BitcoinProcessingLimits,
) -> BitcoinGroupPreparation {
    let mut source_records = if request.observations.len() <= limits.max_observations {
        request
            .observations
            .iter()
            .map(|request| request.observed.clone())
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    source_records.sort_unstable();
    source_records.dedup();
    let mut audit = BitcoinGroupAudit {
        scope: scope.clone(),
        txid: request.txid,
        submitted_observations: request.observations.len(),
        source_records,
        observations: Vec::new(),
        spend_check: None,
        resolved_transaction: None,
    };
    let disposition = match prepare_group(scope, request, asset, limits, &mut audit) {
        Ok(disposition) => disposition,
        Err(error) => BitcoinGroupPreparationDisposition::Failed(error),
    };
    BitcoinGroupPreparation { audit, disposition }
}

pub(crate) fn map_prepared_bitcoin_group(
    prepared: BitcoinGroupPreparation,
    rules: &AccountRules,
) -> BitcoinGroupOutcome {
    let BitcoinGroupPreparation { audit, disposition } = prepared;
    let BitcoinGroupAudit {
        scope,
        txid,
        submitted_observations,
        source_records,
        observations,
        spend_check,
        resolved_transaction,
    } = audit;
    let disposition = match disposition {
        BitcoinGroupPreparationDisposition::Planned(plan) => {
            match apply_account_rules(&plan, rules) {
                Ok(activity) => BitcoinGroupDisposition::Posted(activity),
                Err(error) => BitcoinGroupDisposition::Failed(error.into()),
            }
        }
        BitcoinGroupPreparationDisposition::Skipped(reason) => {
            BitcoinGroupDisposition::Skipped(reason)
        }
        BitcoinGroupPreparationDisposition::NeedsReview(review) => {
            BitcoinGroupDisposition::NeedsReview(review)
        }
        BitcoinGroupPreparationDisposition::Failed(error) => BitcoinGroupDisposition::Failed(error),
    };
    BitcoinGroupOutcome {
        scope,
        txid,
        submitted_observations,
        audit: observations,
        source_records,
        spend_check,
        resolved_transaction,
        disposition,
    }
}

fn prepare_group(
    scope: &BitcoinProcessingScope,
    request: BitcoinGroupRequest<'_>,
    asset: AssetId,
    limits: BitcoinProcessingLimits,
    audit: &mut BitcoinGroupAudit,
) -> Result<BitcoinGroupPreparationDisposition, BitcoinGroupFailure> {
    validate_group(scope, request, limits)?;
    let mut requests = request.observations.iter().collect::<Vec<_>>();
    requests.sort_unstable_by(|left, right| left.observed.cmp(right.observed));
    for (first, second) in requests.iter().zip(requests.iter().skip(1)) {
        if first.observed == second.observed && first != second {
            return Err(BitcoinGroupError::ReusedEvidence {
                evidence: first.observed.clone(),
            }
            .into());
        }
    }
    requests.dedup();

    let Some(first) = requests.first() else {
        return Err(BitcoinGroupError::EmptyGroup.into());
    };
    let spend_check = check_transaction_spends(
        first.transaction,
        scope.snapshot(),
        scope.network(),
        request.spends,
        limits.spends,
    );
    audit.spend_check = Some(spend_check.clone());
    let normalized = normalize_group(request, &requests, limits, &mut audit.observations)?;
    if normalized.has_failures {
        return Err(BitcoinGroupFailure::Normalization);
    }
    if normalized.has_incomplete {
        return Ok(BitcoinGroupPreparationDisposition::NeedsReview(
            normalization::incomplete_review(&audit.observations),
        ));
    }
    let resolved = match reconcile_observations(&normalized.observations) {
        Ok(resolved) => resolved,
        Err(error) => {
            return Ok(BitcoinGroupPreparationDisposition::NeedsReview(
                BitcoinGroupReview::Reconciliation(error),
            ));
        }
    };
    match &spend_check {
        Err(error) => return Err(BitcoinGroupFailure::Spends(error.clone())),
        Ok(BitcoinSpendCheck::NeedsReview(_)) => {
            return Ok(BitcoinGroupPreparationDisposition::NeedsReview(
                BitcoinGroupReview::Spends,
            ));
        }
        Ok(BitcoinSpendCheck::Clear) => {}
    }
    audit.resolved_transaction = Some(resolved.clone());
    Ok(
        match plan_bitcoin_transaction(&resolved, asset).map_err(JournalizeError::from)? {
            PlanOutcome::Planned(plan) => BitcoinGroupPreparationDisposition::Planned(plan),
            PlanOutcome::Skipped(reason) => BitcoinGroupPreparationDisposition::Skipped(reason),
            PlanOutcome::NeedsReview(reason) => BitcoinGroupPreparationDisposition::NeedsReview(
                BitcoinGroupReview::Accounting(reason),
            ),
        },
    )
}

fn count_evidence(
    provenance: &BitcoinNormalizationProvenance,
    count: &mut usize,
    maximum: usize,
) -> Result<(), BitcoinGroupError> {
    for component in provenance.evidence() {
        add_bounded(count, component.evidence().len(), maximum, "evidence_refs")?;
    }
    Ok(())
}

mod scope;
pub use scope::BitcoinProcessingScope;
mod limits;
pub use limits::BitcoinProcessingLimits;
mod outcomes;
pub use outcomes::{
    BitcoinGroupDisposition, BitcoinGroupError, BitcoinGroupFailure, BitcoinGroupOutcome,
};
mod normalization;
use normalization::normalize_group;
mod validation;
use validation::{add_bounded, validate_group};
