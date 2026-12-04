#![doc = "Funding party, channel and fee binding types."]
use crate::bitcoin::{
    BitcoinNormalizationLimits,
    processing::{BitcoinSpendEvidence, BitcoinSpendLimits},
};
use bitcoin::{Network, OutPoint, Transaction, secp256k1::PublicKey};
use clams_bitcoin::{
    ChainConfirmation, EvidenceRef, OwnershipIndex, PrevoutInventory,
    funding::{FundingLimits, FundingObservation},
};
use clams_journal::{
    JournalEnvelope,
    channel::{ChannelParty, FeeAllocation, PushTreatment},
};

#[doc = r" Explicit accounting ownership of a protocol funding key."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundingPartyBinding {
    #[doc = r" Exact compressed funding key."]
    pub funding_key: PublicKey,
    #[doc = r" Caller established complete-scope ownership."]
    pub party: ChannelParty,
    #[doc = r" Immutable support for the ownership assertion."]
    pub evidence: EvidenceRef,
}
#[doc = r" Complete per-output economic policy."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundingChannelBinding {
    #[doc = r" Exact output to which the policy applies."]
    pub outpoint: OutPoint,
    #[doc = r" Both keys, each exactly once."]
    pub parties: [FundingPartyBinding; 2],
    #[doc = r" Caller economic policy, independent of BOLT opening economics."]
    pub push_treatment: PushTreatment,
    #[doc = r" Immutable support for the chosen economic policy."]
    pub policy_evidence: EvidenceRef,
}
#[doc = r" Exact fee allocation supported independently of opener and contributions."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundingFeeBinding {
    #[doc = r" Exact economic fee share."]
    pub allocation: FeeAllocation,
    #[doc = r" Immutable fee allocation support."]
    pub evidence: EvidenceRef,
}
#[doc = r" One raw funding transaction and caller-owned bounded evidence."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct FundingRequest<'a> {
    #[doc = r" Explicit Bitcoin network."]
    pub network: Network,
    #[doc = r" Immutable snapshot used by the spend evidence."]
    pub snapshot: &'a EvidenceRef,
    #[doc = r" Actual funding transaction."]
    pub transaction: &'a Transaction,
    #[doc = r" Raw transaction source record, mapped to a logical wallet."]
    pub observed: &'a EvidenceRef,
    #[doc = r" Caller assertion of active-chain inclusion."]
    pub confirmation: Option<ChainConfirmation>,
    #[doc = r" Explicit ordinary or specialized input-purpose evidence."]
    pub input_purposes: &'a [crate::bitcoin::InputPurposeClaim],
    #[doc = r" Explicit output-purpose evidence; verified funding purposes are added."]
    pub output_purposes: &'a [crate::bitcoin::OutputPurposeClaim],
    #[doc = r" Complete protocol economics and keys."]
    pub protocol: &'a [FundingObservation],
    #[doc = r" Exact-set per-output accounting bindings."]
    pub channels: &'a [FundingChannelBinding],
    #[doc = r" Exact fees; never derived from residual wallet value."]
    pub fees: &'a [FundingFeeBinding],
    #[doc = r" Explicit active-chain selection retaining all observed candidates."]
    pub active_spend: Option<&'a crate::bitcoin::processing::ActiveChainSpendAssertion>,
    #[doc = r" Complete logical wallet scope and explicit ownership assertions."]
    pub ownership: &'a OwnershipIndex,
    #[doc = r" Full previous transactions for transaction-bound values."]
    pub prevouts: &'a PrevoutInventory<'a>,
    #[doc = r" Complete input spend sets from the named snapshot."]
    pub spends: &'a BitcoinSpendEvidence,
}

impl<'a> FundingRequest<'a> {
    #[doc = r" Creates a funding request with empty purpose, protocol, channel and fee slices."]
    #[must_use]
    pub const fn new(
        network: Network,
        snapshot: &'a EvidenceRef,
        transaction: &'a Transaction,
        observed: &'a EvidenceRef,
        ownership: &'a OwnershipIndex,
        prevouts: &'a PrevoutInventory<'a>,
        spends: &'a BitcoinSpendEvidence,
    ) -> Self {
        Self {
            network,
            snapshot,
            transaction,
            observed,
            confirmation: None,
            input_purposes: &[],
            output_purposes: &[],
            protocol: &[],
            channels: &[],
            fees: &[],
            active_spend: None,
            ownership,
            prevouts,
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
    pub const fn with_input_purposes(
        mut self,
        input_purposes: &'a [crate::bitcoin::InputPurposeClaim],
    ) -> Self {
        self.input_purposes = input_purposes;
        self
    }

    #[doc = r" Attaches explicit output purpose assertions."]
    #[must_use]
    pub const fn with_output_purposes(
        mut self,
        output_purposes: &'a [crate::bitcoin::OutputPurposeClaim],
    ) -> Self {
        self.output_purposes = output_purposes;
        self
    }

    #[doc = r" Attaches complete protocol funding observations."]
    #[must_use]
    pub const fn with_protocol(mut self, protocol: &'a [FundingObservation]) -> Self {
        self.protocol = protocol;
        self
    }

    #[doc = r" Attaches exact per-output channel accounting bindings."]
    #[must_use]
    pub const fn with_channels(mut self, channels: &'a [FundingChannelBinding]) -> Self {
        self.channels = channels;
        self
    }

    #[doc = r" Attaches explicit funding fee bindings."]
    #[must_use]
    pub const fn with_fees(mut self, fees: &'a [FundingFeeBinding]) -> Self {
        self.fees = fees;
        self
    }

    #[doc = r" Attaches an explicit active-chain spend selection."]
    #[must_use]
    pub const fn with_active_spend(
        mut self,
        active_spend: Option<&'a crate::bitcoin::processing::ActiveChainSpendAssertion>,
    ) -> Self {
        self.active_spend = active_spend;
        self
    }

    #[doc = r" Replaces the input spend-set evidence."]
    #[must_use]
    pub const fn with_spends(mut self, spends: &'a BitcoinSpendEvidence) -> Self {
        self.spends = spends;
        self
    }
}
#[doc = r" Per-call bounds, applied before retained input copies."]
#[derive(Debug, Clone, Copy, Default)]
pub struct FundingProcessingLimits {
    #[doc = r" Raw protocol interpretation bounds."]
    pub protocol: FundingLimits,
    #[doc = r" Bitcoin normalization and aggregate binding reference bound."]
    pub normalization: BitcoinNormalizationLimits,
    #[doc = r" Spend-set bounds."]
    pub spends: BitcoinSpendLimits,
}
#[doc = r" Atomic accounting disposition; no partial journals accompany review/failure."]
#[derive(Debug)]
pub enum FundingDisposition {
    #[doc = r" All plans mapped successfully, exclusively through channel accounting."]
    Posted(Vec<JournalEnvelope>),
    #[doc = r" The channel planner positively established no owned value."]
    Skipped(clams_journal::channel::ChannelSkipReason),
    #[doc = r" Evidence cannot safely authorize posting."]
    NeedsReview(FundingReview),
    #[doc = r" Invalid input or accounting configuration."]
    Failed(FundingFailure),
}
#[doc = r" Review stage of a funding preparation."]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum FundingReview {
    #[doc = r" At least one protocol assertion remains unresolved."]
    Protocol,
    #[doc = r" No channel opening was supplied."]
    NoChannels,
    #[doc = r" Full transaction evidence is unavailable."]
    IncompleteBitcoin,
    #[doc = r" Complete spend uniqueness was not established."]
    Spends,
    #[doc = r" Existing channel accounting validation requires review."]
    Accounting(clams_journal::channel::ChannelReviewReason),
}
#[doc = r" Typed failure retains its original domain error."]
#[derive(Debug, thiserror::Error)]
pub enum FundingFailure {
    #[doc = r" Bounded input validation failed."]
    #[error("funding input bound exceeded")]
    Limit,
    #[doc = r" Requested network disagrees with supporting evidence."]
    #[error("funding supporting network mismatch")]
    Network,
    #[doc = r" The source canonical identity namespace does not support this network."]
    #[error("unsupported funding canonical network")]
    UnsupportedNetwork,
    #[doc = r" Source canonical identity validation failed."]
    #[error(transparent)]
    SourceIdentity(#[from] clams_source::IdentityError),
    #[doc = r" Missing, duplicate, unrelated, or conflicting binding."]
    #[error("funding binding mismatch at {0}")]
    Binding(OutPoint),
    #[doc = r" Protocol validation failed."]
    #[error(transparent)]
    Protocol(#[from] clams_bitcoin::funding::FundingError),
    #[doc = r" Bitcoin normalization failed."]
    #[error(transparent)]
    Bitcoin(#[from] crate::bitcoin::BitcoinNormalizationError),
    #[doc = r" Bitcoin reconciliation failed."]
    #[error(transparent)]
    Reconcile(#[from] clams_journal::bitcoin::ReconcileError),
    #[doc = r" Spend evidence was malformed."]
    #[error(transparent)]
    Spend(#[from] crate::bitcoin::processing::BitcoinSpendError),
    #[doc = r" An active-chain assertion conflicts with independent evidence."]
    #[error(transparent)]
    ActiveSpend(#[from] crate::bitcoin::processing::ActiveChainSpendError),
    #[doc = r" Channel role or fee facts were invalid."]
    #[error(transparent)]
    Facts(#[from] clams_journal::channel::LifecycleFactsError),
    #[doc = r" Channel planner failed."]
    #[error(transparent)]
    Plan(#[from] clams_journal::channel::ChannelPlanError),
    #[doc = r" Account rule mapping failed."]
    #[error(transparent)]
    Journal(#[from] clams_journal::JournalizeError),
    #[doc = r" Canonical identity construction failed."]
    #[error(transparent)]
    Identity(#[from] clams_journal::channel::ChannelIdError),
    #[doc = r" Journal origin construction failed."]
    #[error(transparent)]
    Origin(#[from] clams_journal::JournalOriginError),
}
