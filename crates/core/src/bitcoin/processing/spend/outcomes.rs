#![doc = "Outcomes of spend conflict resolution."]
use ::bitcoin::{Network, OutPoint, Txid};
use clams_bitcoin::EvidenceRef;
use thiserror::Error;

#[doc = r" One canonical candidate in a conflicting spend set, with all its provenance."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpendConflictCandidate {
    pub(super) txid: Txid,
    pub(super) evidence: Vec<EvidenceRef>,
}

impl SpendConflictCandidate {
    #[doc = r" Returns the candidate spending transaction."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.txid
    }

    #[doc = r" Returns sorted, deduplicated observations of this candidate."]
    #[must_use]
    pub fn evidence(&self) -> &[EvidenceRef] {
        &self.evidence
    }
}

#[doc = r" A spend-evidence condition that prevents final journal posting."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitcoinSpendIssue {
    #[doc = r" No spend lookup result was supplied for a transaction input."]
    MissingInputSet {
        #[doc = r" The unchecked previous output."]
        previous_output: OutPoint,
    },
    #[doc = r" The lookup does not establish that all snapshot candidates were returned."]
    UnknownCompleteness {
        #[doc = r" The incompletely checked previous output."]
        previous_output: OutPoint,
    },
    #[doc = r" The current transaction was absent from its own input's candidate set."]
    MissingCurrentTransaction {
        #[doc = r" The previous output spent by the current transaction."]
        previous_output: OutPoint,
        #[doc = r" The current transaction identifier."]
        txid: Txid,
    },
    #[doc = r" At least one other transaction was observed spending the same previous output."]
    ConflictingSpends {
        #[doc = r" The multiply spent previous output."]
        previous_output: OutPoint,
        #[doc = r" Candidates in transaction-ID order, each with all unique provenance."]
        candidates: Vec<SpendConflictCandidate>,
    },
}

#[doc = r" Result of checking every transaction input against snapshot-bound spend evidence."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitcoinSpendCheck {
    #[doc = r" Every input has a complete set containing only the current transaction."]
    Clear,
    #[doc = r" One or more inputs cannot safely be treated as uniquely spent."]
    NeedsReview(Vec<BitcoinSpendIssue>),
}

#[doc = r" Invalid, contradictory, or resource-unbounded spend evidence."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BitcoinSpendError {
    #[doc = r" A configured resource limit is zero."]
    #[error("spend evidence limit {limit} must be nonzero")]
    ZeroLimit {
        #[doc = r" Name of the zero limit."]
        limit: &'static str,
    },
    #[doc = r" The evidence belongs to a different immutable source snapshot."]
    #[error("spend evidence snapshot does not match the requested snapshot")]
    SnapshotMismatch {
        #[doc = r" Snapshot requested by the processing call."]
        expected: EvidenceRef,
        #[doc = r" Snapshot named by the supplied spend evidence."]
        actual: EvidenceRef,
    },
    #[doc = r" The evidence belongs to a different Bitcoin network."]
    #[error("spend evidence network {actual} does not match requested network {expected}")]
    NetworkMismatch {
        #[doc = r" Network requested by the processing call."]
        expected: Network,
        #[doc = r" Network named by the supplied spend evidence."]
        actual: Network,
    },
    #[doc = r" The supplied input-set count exceeds the configured bound."]
    #[error("spend input-set count {actual} exceeds limit {maximum}")]
    TooManyInputSets {
        #[doc = r" Submitted number of input sets."]
        actual: usize,
        #[doc = r" Configured input-set bound."]
        maximum: usize,
    },
    #[doc = r" The transaction input count exceeds the configured per-transaction bound."]
    #[error("transaction input count {actual} exceeds spend evidence limit {maximum}")]
    TooManyTransactionInputs {
        #[doc = r" Number of inputs in the transaction."]
        actual: usize,
        #[doc = r" Configured input bound."]
        maximum: usize,
    },
    #[doc = r" A transaction spends the same previous output more than once."]
    #[error("transaction contains duplicate input previous output {previous_output}")]
    DuplicateTransactionInput {
        #[doc = r" Canonically selected duplicated previous output."]
        previous_output: OutPoint,
    },
    #[doc = r" The aggregate candidate count exceeds the configured bound."]
    #[error("spend candidate count {actual} exceeds limit {maximum}")]
    TooManyCandidates {
        #[doc = r" Submitted aggregate candidate count."]
        actual: usize,
        #[doc = r" Configured aggregate candidate bound."]
        maximum: usize,
    },
    #[doc = r" Aggregate candidate counting overflowed the platform's index range."]
    #[error("spend candidate count overflowed while enforcing limit {maximum}")]
    CandidateCountOverflow {
        #[doc = r" Configured aggregate candidate bound."]
        maximum: usize,
    },
    #[doc = r" More than one spend set was supplied for an input."]
    #[error("duplicate spend set for previous output {previous_output}")]
    DuplicateInputSet {
        #[doc = r" Duplicated previous output."]
        previous_output: OutPoint,
    },
    #[doc = r" A spend set does not correspond to an input of the transaction."]
    #[error("unexpected spend set for previous output {previous_output}")]
    UnexpectedInputSet {
        #[doc = r" Previous output absent from the transaction inputs."]
        previous_output: OutPoint,
    },
    #[doc = r" Coinbase transactions cannot have ordinary per-input spend sets."]
    #[error("coinbase transaction supplied {actual} spend input sets")]
    CoinbaseInputSets {
        #[doc = r" Number of unexpected input sets."]
        actual: usize,
    },
    #[doc = r" One source observation identifies different candidate transactions."]
    #[error(
        "spend observation {evidence} identifies conflicting transactions for {previous_output}"
    )]
    ConflictingEvidence {
        #[doc = r" Input whose candidate assertions conflict."]
        previous_output: OutPoint,
        #[doc = r" Reused source observation."]
        evidence: Box<EvidenceRef>,
        #[doc = r" Lower conflicting transaction identifier."]
        first: Txid,
        #[doc = r" Higher conflicting transaction identifier."]
        second: Txid,
    },
}
