#![doc = r" Funding observation, terms and identity types."]
use bitcoin::{Network, OutPoint, secp256k1::PublicKey};

use crate::EvidenceRef;

#[doc = r" A caller assertion about one funding output; missing fields stay unknown."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FundingObservation {
    #[doc = r" Original source record."]
    pub evidence: EvidenceRef,
    #[doc = r" Exact funding output, never a BOLT wire channel ID."]
    pub outpoint: OutPoint,
    #[doc = r" Both compressed funding keys, in either order."]
    pub funding_keys: Option<[PublicKey; 2]>,
    #[doc = r" Explicit opening protocol and economic terms."]
    pub terms: Option<FundingTerms>,
}

#[doc = r" Explicit contribution associated with a funding key."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FundingContribution {
    #[doc = r" Contributing peer's funding key."]
    pub funding_key: PublicKey,
    #[doc = r" Contribution in whole satoshis."]
    pub amount_sat: u64,
}

#[doc = r" Protocol-specific asserted opening terms; these are not yet verified."]
#[doc = r""]
#[doc = r" These facts establish no economic purpose: a v1 push may pay for goods,"]
#[doc = r" services, liquidity, or another caller-classified obligation. The interpreter"]
#[doc = r" checks output binding and opening arithmetic, not negotiation, reserves,"]
#[doc = r" commitment-fee affordability, or the depth required to recognize payment."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum FundingTerms {
    #[doc = r" Original single-funder opening, with a potentially sub-satoshi push."]
    V1 {
        #[doc = r" Funding key of the sole funder."]
        funder: PublicKey,
        #[doc = r" Initial transfer to the other peer, in millisatoshis."]
        push_msat: u64,
    },
    #[doc = r" Interactive opening. Either contribution may be zero; BOLT 2 defines no"]
    #[doc = r" `push_msat` in `open_channel2`. Balances equal contributions before fees."]
    V2 {
        #[doc = r" Contributions keyed by the two peers, in either order."]
        contributions: [FundingContribution; 2],
    },
}

#[doc = r" Stable internal identity of a funding output, distinct from wire channel IDs."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FundingIdentity {
    pub(super) network: Network,
    pub(super) outpoint: OutPoint,
}
impl FundingIdentity {
    #[doc = r" Explicit asserted network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }
    #[doc = r" Exact transaction output."]
    #[must_use]
    pub const fn outpoint(&self) -> OutPoint {
        self.outpoint
    }
}

#[doc = r" One canonical funding-key side of a validated opening."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundingSide {
    pub(super) funding_key: PublicKey,
    pub(super) contribution_sat: u64,
    pub(super) opening_balance_msat: u64,
}
impl FundingSide {
    #[doc = r" Peer funding key, not a wallet ownership assertion."]
    #[must_use]
    pub const fn funding_key(&self) -> PublicKey {
        self.funding_key
    }
    #[doc = r" Validated contributed satoshis."]
    #[must_use]
    pub const fn contribution_sat(&self) -> u64 {
        self.contribution_sat
    }
    #[doc = r" Balance before commitment fees, preserving millisatoshis exactly."]
    #[must_use]
    pub const fn opening_balance_msat(&self) -> u64 {
        self.opening_balance_msat
    }
}

#[doc = r" Opening economics validated against the exact raw transaction output."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedChannelFunding {
    pub(super) identity: FundingIdentity,
    pub(super) sides: [FundingSide; 2],
    pub(super) terms: FundingTerms,
    pub(super) evidence: Vec<EvidenceRef>,
}
impl VerifiedChannelFunding {
    #[doc = r" Stable internal funding identity."]
    #[must_use]
    pub const fn identity(&self) -> FundingIdentity {
        self.identity
    }
    #[doc = r" Sides sorted lexicographically by compressed public-key bytes."]
    #[must_use]
    pub const fn sides(&self) -> &[FundingSide; 2] {
        &self.sides
    }
    #[doc = r" Validated opening terms, with V2 contributions canonically ordered."]
    #[must_use]
    pub const fn terms(&self) -> &FundingTerms {
        &self.terms
    }
    #[doc = r" Sorted, deduplicated source provenance."]
    #[must_use]
    pub fn evidence(&self) -> &[EvidenceRef] {
        &self.evidence
    }
}

#[doc = r" Why an output cannot yet produce a verified opening."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FundingReviewReason {
    #[doc = r" No assertion supplies both peer funding keys."]
    MissingFundingKeys,
    #[doc = r" No assertion supplies explicit complete opening terms."]
    MissingOpeningTerms,
    #[doc = r" Assertions disagree; none is selected as authoritative."]
    ConflictingEvidence,
}
#[doc = r" Unresolved output and every original observation supporting review."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundingReview {
    pub(super) identity: FundingIdentity,
    pub(super) reason: FundingReviewReason,
    pub(super) observations: Vec<FundingObservation>,
}
impl FundingReview {
    #[doc = r" Reviewed output identity."]
    #[must_use]
    pub const fn identity(&self) -> FundingIdentity {
        self.identity
    }
    #[doc = r" Missing or conflicting evidence category."]
    #[must_use]
    pub const fn reason(&self) -> FundingReviewReason {
        self.reason
    }
    #[doc = r" Original assertions, including conflicting records."]
    #[must_use]
    pub fn observations(&self) -> &[FundingObservation] {
        &self.observations
    }
}
#[doc = r" Deterministic interpretation, with unresolved outputs kept separate."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundingInterpretation {
    pub(super) channels: Vec<VerifiedChannelFunding>,
    pub(super) reviews: Vec<FundingReview>,
}
impl FundingInterpretation {
    #[doc = r" Independently validated outputs; inspect reviews before posting a group."]
    #[must_use]
    pub fn channels(&self) -> &[VerifiedChannelFunding] {
        &self.channels
    }
    #[doc = r" Outputs that remain unresolved."]
    #[must_use]
    pub fn reviews(&self) -> &[FundingReview] {
        &self.reviews
    }
}
#[doc = r" Work bounds. Callers also bound parsing before constructing inputs."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FundingLimits {
    #[doc = r" Maximum submitted observations, including duplicates."]
    pub max_observations: usize,
    #[doc = r" Maximum serialized transaction bytes."]
    pub max_transaction_bytes: usize,
}
impl FundingLimits {
    #[doc = r" Creates explicit channel funding work bounds."]
    #[must_use]
    pub const fn new(max_observations: usize, max_transaction_bytes: usize) -> Self {
        Self {
            max_observations,
            max_transaction_bytes,
        }
    }
}
impl Default for FundingLimits {
    fn default() -> Self {
        Self::new(4096, crate::MAX_TRANSACTION_BYTES)
    }
}
#[doc = r" Invalid evidence cannot become validated opening economics."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FundingError {
    #[doc = r" Submitted input exceeds an explicit work limit."]
    #[error("channel funding input limit exceeded")]
    LimitExceeded,
    #[doc = r" A record names an output the transaction does not have."]
    #[error("channel funding outpoint mismatch: {0}")]
    OutpointMismatch(OutPoint),
    #[doc = r" An output index does not fit the platform index type."]
    #[error("channel funding output index conversion failed for {outpoint}: {source}")]
    OutpointIndex {
        #[doc = r" Outpoint whose output index could not be converted."]
        outpoint: OutPoint,
        #[doc = r" Underlying conversion failure."]
        #[source]
        source: std::num::TryFromIntError,
    },
    #[doc = r" Keys must be distinct and all economic sides must name them exactly."]
    #[error("invalid channel funding keys: {0}")]
    InvalidKeys(OutPoint),
    #[doc = r" Values exceed Bitcoin's monetary bound or violate opening arithmetic."]
    #[error("invalid channel funding amount: {0}")]
    InvalidAmount(OutPoint),
}
