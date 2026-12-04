#![doc = "Resolved Bitcoin transaction model produced by reconciliation."]
use super::{
    CollaborativeAllocation, Confirmation, ConnectionId, Error, FactsError, InputFact, Network,
    OutputFact, OwnershipScope, TransactionProvenance, Txid,
};

#[doc = r" The deterministic, merged evidence for one Bitcoin transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBitcoinTransaction {
    pub(super) network: Network,
    pub(super) txid: Txid,
    pub(super) confirmation: Option<Confirmation>,
    pub(super) inputs: Vec<InputFact>,
    pub(super) outputs: Vec<OutputFact>,
    pub(super) sources: Vec<ConnectionId>,
    pub(super) ownership_scope: OwnershipScope,
    pub(super) allocation: Option<CollaborativeAllocation>,
    pub(super) provenance: TransactionProvenance,
}
impl ResolvedBitcoinTransaction {
    #[doc = r" Returns the reconciled Bitcoin network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the reconciled transaction ID."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.txid
    }

    #[doc = r" Returns the reconciled active-chain confirmation assertion."]
    #[must_use]
    pub const fn confirmation(&self) -> Option<&Confirmation> {
        self.confirmation.as_ref()
    }

    #[doc = r" Returns canonical inputs with reconciled evidence."]
    #[must_use]
    pub fn inputs(&self) -> &[InputFact] {
        &self.inputs
    }

    #[doc = r" Returns canonical outputs with reconciled evidence."]
    #[must_use]
    pub fn outputs(&self) -> &[OutputFact] {
        &self.outputs
    }

    #[doc = r" Returns sorted, deduplicated source wallet connections."]
    #[must_use]
    pub fn sources(&self) -> &[ConnectionId] {
        &self.sources
    }

    #[doc = r" Returns the complete reconciled ownership scope."]
    #[must_use]
    pub const fn ownership_scope(&self) -> &OwnershipScope {
        &self.ownership_scope
    }

    #[doc = r" Returns the reconciled collaborative allocation, if supplied."]
    #[must_use]
    pub const fn allocation(&self) -> Option<&CollaborativeAllocation> {
        self.allocation.as_ref()
    }

    #[doc = r" Returns transaction provenance."]
    #[must_use]
    pub const fn provenance(&self) -> TransactionProvenance {
        self.provenance
    }

    #[doc = r" Returns bounded logical bytes retained by reconciled transaction facts."]
    #[must_use]
    pub fn retained_bytes(&self) -> usize {
        std::mem::size_of_val(self)
            .saturating_add(
                self.inputs
                    .len()
                    .saturating_mul(std::mem::size_of::<InputFact>()),
            )
            .saturating_add(
                self.outputs
                    .len()
                    .saturating_mul(std::mem::size_of::<OutputFact>()),
            )
            .saturating_add(
                self.sources
                    .len()
                    .saturating_mul(std::mem::size_of::<ConnectionId>()),
            )
            .saturating_add(
                self.ownership_scope
                    .connections()
                    .len()
                    .saturating_mul(std::mem::size_of::<ConnectionId>()),
            )
    }
}
#[doc = r" A conflict encountered while reconciling observations of one transaction."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ReconcileError {
    #[doc = r" No observation was supplied."]
    #[error("at least one transaction observation is required")]
    EmptyObservations,
    #[doc = r" Merged facts violate a structural, monetary, or allocation invariant."]
    #[error("reconciled transaction facts are invalid: {0}")]
    Facts(#[from] FactsError),
    #[doc = r" Transaction-bound observations disagree on version, locktime, RBF, or coinbase status."]
    #[error("transaction observations disagree on transaction provenance")]
    ProvenanceConflict,
    #[doc = r" Transaction-bound observations use different complete wallet scopes."]
    #[error("transaction observations disagree on complete ownership scope")]
    OwnershipScopeConflict,
    #[doc = r" Sources supplied different input outpoint sets."]
    #[error("transaction observations disagree on input shape")]
    InputShapeConflict,
    #[doc = r" Sources supplied different output index sets."]
    #[error("transaction observations disagree on output shape")]
    OutputShapeConflict,
    #[doc = r" Sources supplied distinct collaborative allocations."]
    #[error("transaction observations contain conflicting collaborative allocations")]
    AllocationConflict,
}
