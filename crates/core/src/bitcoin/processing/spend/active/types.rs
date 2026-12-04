#![doc = "Active-chain spend assertion, request and selection types."]
use super::super::BitcoinSpendError;
use super::{BitcoinSpendEvidence, BitcoinSpendIssue};
use bitcoin::{BlockHash, Network, Transaction, Txid};
use clams_bitcoin::{ChainConfirmation, EvidenceRef};

#[doc = r" Caller assertion that one confirmed transaction is on the selected active chain."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveChainSpendAssertion {
    #[doc = r" Exact transaction selected from the retained candidates."]
    pub transaction: Txid,
    #[doc = r" Independently established inclusion, including the historical block time."]
    pub confirmation: ChainConfirmation,
    #[doc = r" Active tip whose chain includes the confirmation block."]
    pub tip_hash: BlockHash,
    #[doc = r" Height of that active tip."]
    pub tip_height: u32,
    #[doc = r" Retained original selection, inclusion, tip and ancestry evidence."]
    #[doc = r" This identity remains separate from the common accounting snapshot."]
    pub evidence: EvidenceRef,
}

#[doc = r" One transaction and the complete observed candidates before chain selection."]
#[derive(Debug, Clone, Copy)]
pub struct ActiveChainSpendRequest<'a> {
    #[doc = r" Transaction bytes bounded by the caller before hashing."]
    pub transaction: &'a Transaction,
    #[doc = r" Confirmation established independently of the selection assertion."]
    pub confirmation: ChainConfirmation,
    #[doc = r" Requested network."]
    pub network: Network,
    #[doc = r" Exact current evidence snapshot."]
    pub snapshot: &'a EvidenceRef,
    #[doc = r" All observed competing candidates; no implicit filtering is allowed."]
    pub spends: &'a BitcoinSpendEvidence,
    #[doc = r" Explicit independently retained current-chain assertion."]
    pub assertion: &'a ActiveChainSpendAssertion,
}

#[doc = r" Checked selection retaining both the full observation set and its active view."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedActiveChainSpends {
    pub(super) observed: BitcoinSpendEvidence,
    pub(super) assertion: ActiveChainSpendAssertion,
    pub(super) selected: BitcoinSpendEvidence,
}

impl SelectedActiveChainSpends {
    #[doc = r" Returns all original observed candidates, including rejected alternatives."]
    #[must_use]
    pub const fn observed(&self) -> &BitcoinSpendEvidence {
        &self.observed
    }

    #[doc = r" Returns the exact retained chain assertion used by this decision."]
    #[must_use]
    pub const fn assertion(&self) -> &ActiveChainSpendAssertion {
        &self.assertion
    }

    #[doc = r" Returns the selected view for the existing transaction accounting planners."]
    #[doc = r" It retains the common accounting snapshot so parent and child views compose."]
    #[doc = r" Retain both candidate sets and the distinct assertion with the outcome."]
    #[must_use]
    pub const fn selected(&self) -> &BitcoinSpendEvidence {
        &self.selected
    }
}

#[doc = r" Explicit selected view or unchanged unresolved observed evidence."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveChainSpendOutcome {
    #[doc = r" Every input has complete observed candidates and an exact chain selection."]
    Selected(Box<SelectedActiveChainSpends>),
    #[doc = r" A selection cannot repair incomplete or missing source evidence."]
    NeedsReview(Vec<BitcoinSpendIssue>),
}

#[doc = r" Invalid source evidence or an assertion that cannot select this transaction."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActiveChainSpendError {
    #[doc = r" Underlying observed spend evidence is malformed or exceeds bounds."]
    #[error(transparent)]
    Spends(#[from] BitcoinSpendError),
    #[doc = r" The selected transaction, confirmation or tip is inconsistent."]
    #[error("active-chain spend assertion does not match the confirmed transaction")]
    ChainBinding,
}
