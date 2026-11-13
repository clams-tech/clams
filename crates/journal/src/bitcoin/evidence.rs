#![doc = r" Caller-supplied bindings for a Bitcoin transaction observation."]

use super::{CollaborativeAllocation, OutputEvidence, PrevoutEvidence};

#[doc = r" Input, output, and collaborative accounting evidence for one transaction."]
#[doc = r""]
#[doc = r" [`super::TransactionObservation::from_transaction`] checks completeness,"]
#[doc = r" ownership scope, output order, and allocation conservation before accepting it."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionEvidence {
    #[doc = r" Previous transaction bindings for every ordinary input."]
    pub prevouts: Vec<PrevoutEvidence>,
    #[doc = r" Ownership and purpose claims for every output."]
    pub outputs: Vec<OutputEvidence>,
    #[doc = r" Exact local allocation when the transaction has collaborative funding."]
    pub allocation: Option<CollaborativeAllocation>,
}
