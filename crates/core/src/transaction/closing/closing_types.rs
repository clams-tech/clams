#![doc = "Prepared closing application, adapter failure and outcome types."]
use crate::closing::ClosingPreparationOutcome;
use clams_bitcoin::{EvidenceRef, closing::CooperativeCloseEvidence};

#[doc = r" Borrowed close facts selected by a durable application record."]
#[derive(Debug, Clone, Copy)]
pub struct PreparedClosingApplication<'a> {
    #[doc = r" Exact retained closing transaction observation."]
    pub observed: &'a EvidenceRef,
    #[doc = r" Exact retained funding transaction observation."]
    pub funding_observed: &'a EvidenceRef,
    #[doc = r" Complete negotiated close facts."]
    pub protocol: &'a CooperativeCloseEvidence,
    #[doc = r" Both protocol participants, in the negotiated key order."]
    pub parties: &'a [crate::funding::FundingPartyBinding; 2],
    #[doc = r" Independent active-chain selection retaining every candidate."]
    pub active_spend: Option<&'a crate::bitcoin::processing::ActiveChainSpendAssertion>,
}

#[doc = r" Typed rejection before the existing close preparer is called."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum PreparedClosingAdapterFailure {
    #[doc = r" No exact retained observation was selected."]
    #[error("selected closing observation is missing")]
    MissingSelectedObservation,
    #[doc = r" No exact retained funding parent was selected."]
    #[error("selected funding observation is missing")]
    MissingFundingObservation,
    #[doc = r" One selected source identity was submitted more than once."]
    #[error("selected closing evidence is ambiguous")]
    AmbiguousSelectedObservation,
    #[doc = r" Retained aliases disagreed before protocol interpretation."]
    #[error("retained closing evidence disagrees: {0}")]
    ObservationMismatch(&'static str),
    #[doc = r" Application facts did not bind to the exact selected source identities."]
    #[error("closing application binding mismatch: {0}")]
    BindingMismatch(&'static str),
    #[doc = r" Shared transaction index construction rejected the bounded input."]
    #[error("transaction preparation rejected retained evidence: {0}")]
    TransactionPreparation(&'static str),
    #[doc = r" Explicit chain selection could not establish complete current spends."]
    #[error(transparent)]
    ActiveSpend(#[from] super::super::ActiveChainSelectionError),
    #[doc = r" Adapter input exceeded its pre-copy bounds."]
    #[error("closing adapter input exceeds {0}")]
    Limit(&'static str),
}

#[doc = r" Successful close preparation and the active-chain selection it used."]
#[derive(Debug)]
pub struct PreparedClosingAdapterOutcome {
    #[doc = r" Original and selected candidate sets, retained together."]
    pub active_spend: Option<Box<crate::bitcoin::processing::SelectedActiveChainSpends>>,
    #[doc = r" Existing atomic close preparation and economic audit."]
    pub closing: ClosingPreparationOutcome,
}
