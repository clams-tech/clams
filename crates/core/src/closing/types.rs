#![doc = "Cooperative closing binding, request and evidence types."]
use crate::bitcoin::{InputPurposeClaim, OutputPurposeClaim, processing::BitcoinSpendEvidence};
use crate::{channel_close::CloseAudit, prepared::AuditedOutcome};
use bitcoin::{Network, Transaction};
use clams_bitcoin::closing::CloseReview;
use clams_bitcoin::{
    ChainConfirmation, EvidenceRef, OwnershipIndex, SpentOutputRecord,
    closing::{CooperativeCloseEvidence, VerifiedCooperativeClose},
};

#[doc = r" One complete close with explicit protocol and accounting evidence."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct ClosingRequest<'a> {
    #[doc = r" Caller asserted Bitcoin network."]
    pub network: Network,
    #[doc = r" Durable complete input artifact, including ownership and original native payloads."]
    pub archive: &'a EvidenceRef,
    #[doc = r" Immutable spend-index snapshot."]
    pub snapshot: &'a EvidenceRef,
    #[doc = r" Complete closing transaction."]
    pub transaction: &'a Transaction,
    #[doc = r" Funding output this close spends, with the evidence that reports it."]
    pub funding: &'a SpentOutputRecord,
    #[doc = r" Original transaction observation mapped to an in-scope wallet source."]
    pub observed: &'a EvidenceRef,
    #[doc = r" Active-chain inclusion asserted by the caller."]
    pub confirmation: Option<ChainConfirmation>,
    #[doc = r" Complete final economic state and negotiated close construction."]
    pub protocol: &'a CooperativeCloseEvidence,
    #[doc = r" Both participants, each exactly once, matched by funding key."]
    pub parties: &'a [crate::funding::FundingPartyBinding; 2],
    #[doc = r" Explicit purpose assertions; verified funding input purpose is added."]
    pub input_purposes: &'a [InputPurposeClaim],
    #[doc = r" Explicit output purposes; ownership alone cannot establish ordinary value."]
    pub output_purposes: &'a [OutputPurposeClaim],
    #[doc = r" Complete network-bound ownership scope."]
    pub ownership: &'a OwnershipIndex,
    #[doc = r" Complete spend sets for the funding input."]
    pub spends: &'a BitcoinSpendEvidence,
}

impl<'a> ClosingRequest<'a> {
    #[doc = r" Creates a cooperative close request with empty purpose claims and no confirmation."]
    #[must_use]
    pub const fn new(
        network: Network,
        archive: &'a EvidenceRef,
        snapshot: &'a EvidenceRef,
        transaction: &'a Transaction,
        observed: &'a EvidenceRef,
        close: (
            &'a SpentOutputRecord,
            &'a CooperativeCloseEvidence,
            &'a [crate::funding::FundingPartyBinding; 2],
        ),
        evidence: (&'a OwnershipIndex, &'a BitcoinSpendEvidence),
    ) -> Self {
        let (funding, protocol, parties) = close;
        let (ownership, spends) = evidence;
        Self {
            network,
            archive,
            snapshot,
            transaction,
            funding,
            observed,
            confirmation: None,
            protocol,
            parties,
            input_purposes: &[],
            output_purposes: &[],
            ownership,
            spends,
        }
    }

    #[doc = r" Attaches the caller-asserted active-chain confirmation."]
    #[must_use]
    pub const fn with_confirmation(mut self, confirmation: Option<ChainConfirmation>) -> Self {
        self.confirmation = confirmation;
        self
    }

    #[doc = r" Attaches explicit input purpose assertions."]
    #[must_use]
    pub const fn with_input_purposes(mut self, input_purposes: &'a [InputPurposeClaim]) -> Self {
        self.input_purposes = input_purposes;
        self
    }

    #[doc = r" Attaches explicit output purpose assertions."]
    #[must_use]
    pub const fn with_output_purposes(mut self, output_purposes: &'a [OutputPurposeClaim]) -> Self {
        self.output_purposes = output_purposes;
        self
    }
}
#[doc = r" Per-transaction bounds applied before copying evidence."]
pub use crate::channel_close::CloseProcessingLimits as ClosingProcessingLimits;
#[doc = r" Owned submitted evidence retained after successful size validation."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosingEvidence {
    #[doc = r" Exact historic closing transaction, including witness."]
    pub transaction: Transaction,
    #[doc = r" Funding output the close spends, with the evidence that reports it."]
    pub funding: SpentOutputRecord,
    #[doc = r" Full final balances, scripts and negotiated protocol evidence."]
    pub protocol: CooperativeCloseEvidence,
    #[doc = r" Explicit participant ownership bindings."]
    pub parties: [crate::funding::FundingPartyBinding; 2],
    #[doc = r" Submitted input purpose claims."]
    pub input_purposes: Vec<InputPurposeClaim>,
    #[doc = r" Submitted output purpose claims."]
    pub output_purposes: Vec<OutputPurposeClaim>,
}
#[doc = r" Reproducible transaction-local audit, including unsuccessful outcomes."]
pub type ClosingAudit = CloseAudit<ClosingEvidence, Result<VerifiedCooperativeClose, CloseReview>>;
#[doc = r" Atomic accounting disposition; reviews and failures contain no journals."]
pub use crate::channel_close::CloseDisposition as ClosingDisposition;
#[doc = r" Typed composition failure."]
pub use crate::channel_close::CloseFailure as ClosingFailure;
#[doc = r" Unresolved processing stage, detailed in the accompanying audit."]
pub use crate::channel_close::CloseReview as ClosingReview;
#[doc = r" Audit and exclusive accounting result, to persist together."]
pub type ClosingOutcome = AuditedOutcome<ClosingAudit, ClosingDisposition>;

impl From<ClosingRequest<'_>> for ClosingEvidence {
    fn from(request: ClosingRequest<'_>) -> Self {
        ClosingEvidence {
            transaction: request.transaction.clone(),
            funding: request.funding.clone(),
            protocol: request.protocol.clone(),
            parties: request.parties.clone(),
            input_purposes: request.input_purposes.to_vec(),
            output_purposes: request.output_purposes.to_vec(),
        }
    }
}
