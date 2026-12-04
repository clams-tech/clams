#![doc = "Transaction request, channel observation and processing limit types."]
use bitcoin::{Network, OutPoint, Transaction, Txid};
use clams_bitcoin::{ChainConfirmation, EvidenceRef, OwnershipIndex, PrevoutInventory};
use clams_journal::bitcoin::SpecializedPurpose;
use clams_source::{
    OriginalPayload,
    routing::{ChannelDecodeError, ChannelRecordKind, NativeChannelRecord},
};

use crate::bitcoin::{
    BitcoinNormalizationRequest, InputPurposeClaim, OutputPurposeClaim,
    processing::{
        BitcoinGroupOutcome, BitcoinProcessingLimits, BitcoinProcessingScope, BitcoinSpendEvidence,
    },
};

#[doc = r" Native channel bytes and their explicit source/network attribution."]
#[derive(Clone, Copy)]
pub struct NativeChannelObservation<'a> {
    #[doc = r" Caller-established network; native transaction identifiers do not encode it."]
    pub network: Network,
    #[doc = r" Immutable source record identity."]
    pub observed: &'a EvidenceRef,
    #[doc = r" Native API response-object shape."]
    pub kind: ChannelRecordKind,
    #[doc = r" Original bytes and encoding metadata."]
    pub payload: &'a OriginalPayload,
}

#[doc = r" Caller assertion about channel enumeration within the entire processing scope."]
#[doc = r""]
#[doc = r" Complete covers all source mappings and the same immutable snapshot, including"]
#[doc = r" historical funding outpoints needed for routing. It is not complete wallet history."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelIndexCoverage {
    #[doc = r" All channel routing records for this snapshot and source scope were supplied."]
    Complete {
        #[doc = r" Exact snapshot, network and complete source mapping enumerated."]
        scope: BitcoinProcessingScope,
        #[doc = r" Retained enumeration and scope evidence."]
        evidence: EvidenceRef,
    },
    #[doc = r" Missing records could hide a channel transaction."]
    Incomplete {
        #[doc = r" Exact snapshot, network and source mapping for the partial enumeration."]
        scope: BitcoinProcessingScope,
        #[doc = r" Retained evidence describing the known coverage."]
        evidence: EvidenceRef,
    },
}

#[doc = r" One transaction group and the API evidence needed to select its accounting route."]
#[non_exhaustive]
pub struct TransactionRequest<'a> {
    #[doc = r" Immutable source and network scope."]
    pub scope: &'a BitcoinProcessingScope,
    #[doc = r" Requested transaction identity."]
    pub txid: Txid,
    #[doc = r" All transaction observations, including aliases and witness variants."]
    pub observations: &'a [BitcoinNormalizationRequest<'a>],
    #[doc = r" Explicit ownership assertions; script control does not establish purpose."]
    pub ownership: &'a OwnershipIndex,
    #[doc = r" Available full previous transactions."]
    pub prevouts: &'a PrevoutInventory<'a>,
    #[doc = r" Snapshot-bound complete or partial spend sets."]
    pub spends: &'a BitcoinSpendEvidence,
    #[doc = r" Native channel objects for the asserted channel index."]
    pub channels: &'a [NativeChannelObservation<'a>],
    #[doc = r" Channel enumeration coverage, independent of ownership coverage."]
    pub channel_index: ChannelIndexCoverage,
}

impl<'a> TransactionRequest<'a> {
    #[doc = r" Creates a transaction routing request with no native channel objects."]
    #[must_use]
    pub const fn new(
        scope: &'a BitcoinProcessingScope,
        txid: Txid,
        observations: &'a [BitcoinNormalizationRequest<'a>],
        ownership: &'a OwnershipIndex,
        prevouts: &'a PrevoutInventory<'a>,
        spends: &'a BitcoinSpendEvidence,
        channel_index: ChannelIndexCoverage,
    ) -> Self {
        Self {
            scope,
            txid,
            observations,
            ownership,
            prevouts,
            spends,
            channels: &[],
            channel_index,
        }
    }

    #[doc = r" Attaches native channel objects for the asserted channel index."]
    #[must_use]
    pub const fn with_channels(mut self, channels: &'a [NativeChannelObservation<'a>]) -> Self {
        self.channels = channels;
        self
    }
}

#[doc = r" Bounds checked before transaction hashing, native decoding, or input cloning."]
#[derive(Debug, Clone, Copy)]
pub struct TransactionProcessingLimits {
    #[doc = r" Maximum native objects, counting duplicate aliases."]
    pub max_native_records: usize,
    #[doc = r" Maximum bytes in one native object."]
    pub max_native_record_bytes: usize,
    #[doc = r" Maximum aggregate native bytes, counting repeats."]
    pub max_native_bytes: usize,
    #[doc = r" Maximum aggregate transaction bytes, including every previous transaction."]
    pub max_transaction_bytes: usize,
    #[doc = r" Existing ordinary transaction, purpose, provenance and spend bounds."]
    pub bitcoin: BitcoinProcessingLimits,
}

impl Default for TransactionProcessingLimits {
    fn default() -> Self {
        Self {
            max_native_records: 1_024,
            max_native_record_bytes: 1_000_000,
            max_native_bytes: 16_000_000,
            max_transaction_bytes: 32_000_000,
            bitcoin: BitcoinProcessingLimits::default(),
        }
    }
}

#[doc = r" Required exact evidence unavailable from the supported native API observations."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MissingChannelEvidence {
    #[doc = r" Both funding keys, including a binding to the reporting participant."]
    FundingKeys,
    #[doc = r" Historical establishment terms and exact original contributions."]
    EstablishmentTerms,
    #[doc = r" Exact opening push, retaining millisatoshi precision."]
    ExactOpeningPush,
    #[doc = r" Historical final balances before closing fees, with millisatoshi precision."]
    FinalChannelState,
    #[doc = r" Negotiated closing protocol, shutdown scripts, fee and selected candidate."]
    ClosingNegotiation,
    #[doc = r" An accounting interpreter for other or unclassified funding spends."]
    SupportedCloseInterpretation,
    #[doc = r" An accounting interpreter distinguishing delivered wallet value from channel claims."]
    SupportedDescendantInterpretation,
}

#[doc = r" Explicit blockers; each prevents the entire group from ordinary dispatch."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TransactionReview {
    #[doc = r" A bound failed before copying inputs."]
    LimitExceeded {
        #[doc = r" Bound name; zero limits are rejected as well."]
        limit: &'static str,
        #[doc = r" Configured maximum."]
        maximum: usize,
    },
    #[doc = r" There is no raw transaction observation to route."]
    EmptyGroup,
    #[doc = r" Source mapping, network or immutable spend snapshot differs from scope."]
    ScopeMismatch,
    #[doc = r" A native record or transaction comes from an unmapped source."]
    UnmappedSource(EvidenceRef),
    #[doc = r" The supplied raw transaction does not match the requested txid."]
    DifferentTransaction(EvidenceRef),
    #[doc = r" Transaction observations differ in full consensus bytes, including witness."]
    DifferentTransactionBytes,
    #[doc = r" One immutable reference identifies differing submitted records."]
    ReusedEvidence(EvidenceRef),
    #[doc = r" Native payload decoding failed; the typed error and bytes are retained."]
    MalformedNative(EvidenceRef),
    #[doc = r" The channel index is incomplete for the full snapshot/source scope."]
    IncompleteChannelIndex,
    #[doc = r" Native funding output index/value disagrees with the actual transaction."]
    FundingOutputMismatch(OutPoint),
    #[doc = r" A native close anchor names this transaction without spending its funding output."]
    ClosingAnchorWithoutFundingSpend(OutPoint),
    #[doc = r" Native closing anchors, classifications or capacities contradict one another."]
    ConflictingChannelRecords(OutPoint),
    #[doc = r" A specialized input or output purpose prohibits ordinary fallback."]
    SpecializedPurpose(SpecializedPurpose),
    #[doc = r" Candidate needs exact evidence the supported read-only APIs do not supply."]
    MissingChannelEvidence {
        #[doc = r" Channel that requires review."]
        funding_outpoint: OutPoint,
        #[doc = r" Missing fact; never filled from balances, labels or residual amounts."]
        missing: MissingChannelEvidence,
    },
}

#[doc = r" Exact owned raw observation, including every supplied purpose assertion."]
#[derive(Clone, PartialEq, Eq)]
pub struct TransactionObservationAudit {
    #[doc = r" Full transaction retaining witness data."]
    pub transaction: Transaction,
    #[doc = r" Original source identity."]
    pub observed: EvidenceRef,
    #[doc = r" Caller-established confirmation."]
    pub confirmation: Option<ChainConfirmation>,
    #[doc = r" All input purposes, including conflicting or duplicate claims."]
    pub input_purposes: Vec<InputPurposeClaim>,
    #[doc = r" All output purposes, including conflicting or duplicate claims."]
    pub output_purposes: Vec<OutputPurposeClaim>,
}

#[doc = r" Original native object and the result of strict decoding."]
#[derive(PartialEq, Eq)]
pub(super) struct DecodedChannel {
    pub(super) network: Network,
    pub(super) observed: EvidenceRef,
    pub(super) kind: ChannelRecordKind,
    pub(super) payload: OriginalPayload,
    pub(super) decoded: Result<NativeChannelRecord, ChannelDecodeError>,
}

#[doc = r" Owned copies of the submitted observations, previous transactions and native"]
#[doc = r" channel objects that routing classification compares."]
pub(super) struct RoutingInputs {
    pub(super) observations: Vec<TransactionObservationAudit>,
    pub(super) prevouts: Vec<TransactionObservationAudit>,
    pub(super) channels: Vec<DecodedChannel>,
}

#[doc = r" Exactly one accounting route; specialized candidates never emit journals here."]
#[derive(Debug)]
pub enum TransactionDisposition {
    #[doc = r" Existing ordinary processor ran exactly once; inspect its disposition."]
    Ordinary(Box<BitcoinGroupOutcome>),
    #[doc = r" No accounting processor ran and no journals were produced."]
    NeedsReview(Vec<TransactionReview>),
}
