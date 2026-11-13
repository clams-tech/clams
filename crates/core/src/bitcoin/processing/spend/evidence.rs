#![doc = "Spend candidates and set completeness evidence for Bitcoin spends."]
use super::BitcoinSpendError;
use ::bitcoin::{Network, OutPoint, Txid};
use clams_bitcoin::EvidenceRef;

#[doc = r" Whether a spend set covers every candidate in the identified evidence snapshot."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendSetCompleteness {
    #[doc = r" Every candidate spend in the snapshot is represented."]
    Complete,
    #[doc = r" The caller has not established that every candidate is represented."]
    Unknown,
}

#[doc = r" One evidenced transaction that spends a particular previous output."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpendCandidate {
    pub(super) txid: Txid,
    pub(super) evidence: EvidenceRef,
}

impl SpendCandidate {
    #[doc = r" Associates a spending transaction with the source record that observed it."]
    #[must_use]
    pub const fn new(txid: Txid, evidence: EvidenceRef) -> Self {
        Self { txid, evidence }
    }

    #[doc = r" Returns the spending transaction identifier."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.txid
    }

    #[doc = r" Returns the source record that observed this spend."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
}

#[doc = r" Candidate spends observed for one transaction input."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputSpendSet {
    pub(super) outpoint: OutPoint,
    pub(super) completeness: SpendSetCompleteness,
    pub(super) candidates: Vec<SpendCandidate>,
}

impl InputSpendSet {
    #[doc = r" Constructs a spend set for later validation against a transaction and snapshot."]
    #[must_use]
    pub const fn new(
        outpoint: OutPoint,
        completeness: SpendSetCompleteness,
        candidates: Vec<SpendCandidate>,
    ) -> Self {
        Self {
            outpoint,
            completeness,
            candidates,
        }
    }

    #[doc = r" Returns the previous output whose spends were queried."]
    #[must_use]
    pub const fn outpoint(&self) -> OutPoint {
        self.outpoint
    }

    #[doc = r" Returns whether the candidate set is complete within the snapshot."]
    #[must_use]
    pub const fn completeness(&self) -> SpendSetCompleteness {
        self.completeness
    }

    #[doc = r" Returns the source observations supplied for candidate spends."]
    #[must_use]
    pub fn candidates(&self) -> &[SpendCandidate] {
        &self.candidates
    }
}

#[doc = r" Spend evidence read from one immutable source snapshot and Bitcoin network."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitcoinSpendEvidence {
    pub(super) snapshot: EvidenceRef,
    pub(super) network: Network,
    pub(super) sets: Vec<InputSpendSet>,
}

impl BitcoinSpendEvidence {
    #[doc = r" Constructs snapshot-bound spend evidence for later transaction checking."]
    #[must_use]
    pub const fn new(snapshot: EvidenceRef, network: Network, sets: Vec<InputSpendSet>) -> Self {
        Self {
            snapshot,
            network,
            sets,
        }
    }

    #[doc = r" Returns the immutable import snapshot that supplied every spend set."]
    #[must_use]
    pub const fn snapshot(&self) -> &EvidenceRef {
        &self.snapshot
    }

    #[doc = r" Returns the Bitcoin network on which the spends were observed."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the per-input spend sets."]
    #[must_use]
    pub fn sets(&self) -> &[InputSpendSet] {
        &self.sets
    }
}

#[doc = r" Per-transaction resource limits for checking spend evidence."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitcoinSpendLimits {
    pub(super) max_input_sets: usize,
    pub(super) max_candidates: usize,
}

impl BitcoinSpendLimits {
    #[doc = r" Creates nonzero bounds for transaction inputs, input sets, and candidates."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`BitcoinSpendError::ZeroLimit`] if either bound is zero."]
    pub const fn try_new(
        max_input_sets: usize,
        max_candidates: usize,
    ) -> Result<Self, BitcoinSpendError> {
        if max_input_sets == 0 {
            return Err(BitcoinSpendError::ZeroLimit {
                limit: "max_input_sets",
            });
        }
        if max_candidates == 0 {
            return Err(BitcoinSpendError::ZeroLimit {
                limit: "max_candidates",
            });
        }
        Ok(Self {
            max_input_sets,
            max_candidates,
        })
    }

    #[doc = r" Whether the evidence stays within the input-set and aggregate-candidate bounds."]
    #[must_use]
    pub fn admits(self, evidence: &BitcoinSpendEvidence) -> bool {
        evidence.sets().len() <= self.max_input_sets
            && evidence
                .sets()
                .iter()
                .try_fold(0usize, |sum, set| sum.checked_add(set.candidates().len()))
                .is_some_and(|sum| sum <= self.max_candidates)
    }

    #[doc = r" Returns the maximum transaction inputs or supplied per-input spend sets."]
    #[must_use]
    pub const fn max_input_sets(self) -> usize {
        self.max_input_sets
    }

    #[doc = r" Returns the maximum aggregate number of candidate observations."]
    #[must_use]
    pub const fn max_candidates(self) -> usize {
        self.max_candidates
    }
}

impl Default for BitcoinSpendLimits {
    fn default() -> Self {
        Self {
            max_input_sets: 100_000,
            max_candidates: 100_000,
        }
    }
}
