#![doc = "Outcomes and failures of Bitcoin group processing."]
use super::{
    BitcoinGroupAudit, BitcoinGroupReview, BitcoinObservationAudit, BitcoinProcessingScope,
};
use super::{BitcoinSpendCheck, BitcoinSpendError};
use bitcoin::{Network, Txid};
use clams_bitcoin::EvidenceRef;
use clams_journal::{
    JournalizeError, JournalizedActivity,
    bitcoin::{ResolvedBitcoinTransaction, SkipReason},
};
use thiserror::Error;

#[doc = r" Failure to process a present transaction, which must never imply disappearance."]
#[derive(Debug, Error)]
pub enum BitcoinGroupFailure {
    #[doc = r" The group violates its processing contract."]
    #[error(transparent)]
    Group(#[from] BitcoinGroupError),
    #[doc = r" At least one source observation failed normalization; see its audit entry."]
    #[error("one or more source observations failed normalization")]
    Normalization,
    #[doc = r" Input spend assertions violate their contract."]
    #[error(transparent)]
    Spends(#[from] BitcoinSpendError),
    #[doc = r" Account mapping or journal construction failed."]
    #[error(transparent)]
    Journalize(#[from] JournalizeError),
}

#[doc = r" Exactly one accounting disposition for a complete transaction group."]
#[derive(Debug)]
pub enum BitcoinGroupDisposition {
    #[doc = r" Validated accounting and the account-rule decisions that explain it."]
    Posted(JournalizedActivity),
    #[doc = r" The planner established that no journal is needed."]
    Skipped(SkipReason),
    #[doc = r" Present source facts require review; preserve any prior journal during replay."]
    NeedsReview(BitcoinGroupReview),
    #[doc = r" Processing failed; preserve any prior journal during replay."]
    Failed(BitcoinGroupFailure),
}

#[doc = r" One streamed transaction result; callers retain it before advancing a checkpoint."]
#[derive(Debug)]
#[must_use]
pub struct BitcoinGroupOutcome {
    pub(super) scope: BitcoinProcessingScope,
    pub(super) txid: Txid,
    pub(super) submitted_observations: usize,
    pub(super) audit: Vec<BitcoinObservationAudit>,
    pub(super) source_records: Vec<EvidenceRef>,
    pub(super) spend_check: Option<Result<BitcoinSpendCheck, BitcoinSpendError>>,
    pub(super) resolved_transaction: Option<ResolvedBitcoinTransaction>,
    pub(super) disposition: BitcoinGroupDisposition,
}

impl BitcoinGroupOutcome {
    #[doc = r" Returns the exact shared source mapping, network, revision, and report interval."]
    #[must_use]
    pub const fn scope(&self) -> &BitcoinProcessingScope {
        &self.scope
    }
    #[doc = r" Returns the evidence revision used for this result."]
    #[must_use]
    pub fn snapshot(&self) -> &EvidenceRef {
        self.scope.snapshot()
    }
    #[doc = r" Returns the Bitcoin network."]
    #[must_use]
    pub fn network(&self) -> Network {
        self.scope.network()
    }
    #[doc = r" Returns the transaction's group identity, including on failure."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.txid
    }
    #[doc = r" Returns the submitted observation count, including exact duplicates."]
    #[must_use]
    pub const fn submitted_observations(&self) -> usize {
        self.submitted_observations
    }
    #[doc = r" Returns audits in source-reference order; exact repeated observations are idempotent."]
    #[must_use]
    pub fn audit(&self) -> &[BitcoinObservationAudit] {
        &self.audit
    }
    #[doc = r" Returns every unique submitted record identity in canonical order."]
    #[doc = r""]
    #[doc = r" Identities survive early failures. If the observation-count bound itself"]
    #[doc = r" is exceeded, this slice is empty to avoid copying oversized input."]
    #[must_use]
    pub fn source_records(&self) -> &[EvidenceRef] {
        &self.source_records
    }
    #[doc = r" Returns independent spend diagnostics even when normalization also failed."]
    #[doc = r""]
    #[doc = r" None means invalid group structure prevented the spend check. A clear"]
    #[doc = r" result refers to the complete candidate sets retained in the input snapshot."]
    #[must_use]
    pub const fn spend_check(&self) -> Option<&Result<BitcoinSpendCheck, BitcoinSpendError>> {
        self.spend_check.as_ref()
    }
    #[doc = r" Returns exact transaction facts after normalization, reconciliation and clear spends."]
    #[doc = r""]
    #[doc = r" This does not establish accepted accounting, economic ownership, basis or"]
    #[doc = r" complete history. Accounting reviews and mapping failures can retain these"]
    #[doc = r" facts; callers must still inspect the disposition and supply economic policy."]
    #[doc = r" Earlier failures retain their audits with no resolved transaction. The same"]
    #[doc = r" bounded value moves into [`BitcoinGroupAudit`] when this outcome is consumed."]
    #[must_use]
    pub const fn resolved_transaction(&self) -> Option<&ResolvedBitcoinTransaction> {
        self.resolved_transaction.as_ref()
    }
    #[doc = r" Returns the transaction's accounting disposition."]
    #[must_use]
    pub const fn disposition(&self) -> &BitcoinGroupDisposition {
        &self.disposition
    }
    #[doc = r" Takes the accounting disposition while leaving audit ownership to the caller."]
    #[must_use]
    pub fn into_parts(self) -> (BitcoinGroupAudit, BitcoinGroupDisposition) {
        (
            BitcoinGroupAudit {
                scope: self.scope,
                txid: self.txid,
                submitted_observations: self.submitted_observations,
                source_records: self.source_records,
                observations: self.audit,
                spend_check: self.spend_check,
                resolved_transaction: self.resolved_transaction,
            },
            self.disposition,
        )
    }
}

#[doc = r" Invalid group inputs or aggregate resource limits."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BitcoinGroupError {
    #[doc = r" Resource limits must be positive."]
    #[error("processing limit {limit} must be nonzero")]
    ZeroLimit {
        #[doc = r" Name of the invalid bound."]
        limit: &'static str,
    },
    #[doc = r" A group must contain an observation."]
    #[error("transaction group has no observations")]
    EmptyGroup,
    #[doc = r" Input size exceeded its explicit bound before unbounded processing."]
    #[error("transaction group exceeds {limit} limit {maximum}")]
    LimitExceeded {
        #[doc = r" Bound that was exceeded."]
        limit: &'static str,
        #[doc = r" Configured maximum."]
        maximum: usize,
    },
    #[doc = r" A record belongs to another transaction group."]
    #[error("expected transaction {expected}, found {actual}")]
    DifferentTransaction {
        #[doc = r" Group identity."]
        expected: Txid,
        #[doc = r" Transaction identity derived from raw bytes."]
        actual: Txid,
    },
    #[doc = r" The previous-transaction inventory uses another network."]
    #[error("previous-transaction inventory uses a different network")]
    DifferentNetwork,
    #[doc = r" The group changes the set of logical wallets or source aliases."]
    #[error("ownership source mapping differs from processing scope")]
    DifferentOwnershipScope,
    #[doc = r" One immutable source record was reused for different facts."]
    #[error("source evidence {evidence} is reused for differing observations")]
    ReusedEvidence {
        #[doc = r" The contradictory immutable record reference."]
        evidence: EvidenceRef,
    },
}
