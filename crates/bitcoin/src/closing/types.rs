#![doc = r" Cooperative close evidence and allocation types."]
use crate::EvidenceRef;
use bitcoin::{Network, OutPoint, ScriptBuf, Txid, secp256k1::PublicKey};

#[doc = r" A peer in the supplied funding-key order, independent of wallet ownership."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseSide {
    #[doc = r" First supplied key."]
    First,
    #[doc = r" Second supplied key."]
    Second,
}
impl CloseSide {
    #[doc = r" Index into the supplied two-sided evidence."]
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
        }
    }
}
#[doc = r" Explicit agreed protocol construction terms."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseProtocol {
    #[doc = r" Original `closing_signed` construction."]
    Legacy {
        #[doc = r" Sole original funder and negotiated fee payer."]
        funder: CloseSide,
        #[doc = r" Each signer's channel dust threshold, applied to both outputs."]
        dust_limits_sat: [u64; 2],
    },
    #[doc = r" Negotiated `option_simple_close` construction."]
    Simple {
        #[doc = r" Sender of the selected `closing_complete`, who pays its fee."]
        closer: CloseSide,
    },
}
#[doc = r" Complete caller assertions needed to interpret one historical close."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CooperativeCloseEvidence {
    #[doc = r" Asserted network; raw transactions do not identify it."]
    pub network: Network,
    #[doc = r" Exact funding output being spent."]
    pub funding_outpoint: OutPoint,
    #[doc = r" Distinct compressed funding keys, in lexicographic serialized-key order."]
    pub funding_keys: [PublicKey; 2],
    #[doc = r" Final balances before closing fees, including refunded commitment fees."]
    pub final_balances_msat: [u64; 2],
    #[doc = r" Agreed shutdown scripts (or selected simple-close message scripts)."]
    pub scripts: [ScriptBuf; 2],
    #[doc = r" Negotiated fee, distinct from actual miner fee."]
    pub fee_sat: u64,
    #[doc = r" Agreed construction and selected output variant."]
    pub protocol: CloseProtocol,
    #[doc = r" Whether `option_shutdown_anysegwit` was negotiated."]
    pub shutdown_anysegwit: bool,
    #[doc = r" Explicit assertion that neither commitment has HTLCs (including trimmed"]
    #[doc = r" HTLCs), pending updates/revocations, or an unfinished splice."]
    pub settled: bool,
    #[doc = r" Funding transaction, final channel state, and selected negotiation records."]
    pub evidence: [EvidenceRef; 3],
}
#[doc = r" Exact allocation for one funding-key peer."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseSideAllocation {
    pub(super) funding_key: PublicKey,
    pub(super) received_sat: u64,
    pub(super) fee_msat: u64,
    pub(super) negotiated_fee_sat: u64,
    pub(super) rounding_loss_msat: u64,
    pub(super) omitted_value_sat: u64,
    pub(super) omission: Option<CloseOmission>,
    pub(super) output_index: Option<u32>,
}
impl CloseSideAllocation {
    #[doc = r" Why whole-satoshi value was removed, if any."]
    #[must_use]
    pub const fn omission(&self) -> Option<CloseOmission> {
        self.omission
    }
    #[doc = r" This peer's negotiated closing fee allocation."]
    #[must_use]
    pub const fn negotiated_fee_sat(&self) -> u64 {
        self.negotiated_fee_sat
    }
    #[doc = r" Sub-satoshi final balance lost to mandatory output rounding."]
    #[must_use]
    pub const fn rounding_loss_msat(&self) -> u64 {
        self.rounding_loss_msat
    }
    #[doc = r" Whole satoshis lost to trimming, voluntary omission, or `OP_RETURN`."]
    #[must_use]
    pub const fn omitted_value_sat(&self) -> u64 {
        self.omitted_value_sat
    }
    #[doc = r" Peer funding key; does not establish wallet ownership."]
    #[must_use]
    pub const fn funding_key(&self) -> PublicKey {
        self.funding_key
    }
    #[doc = r" Actual transaction output value (zero for omission or `OP_RETURN`)."]
    #[must_use]
    pub const fn received_sat(&self) -> u64 {
        self.received_sat
    }
    #[doc = r" Total miner fee contribution, including rounding and eliminated value."]
    #[must_use]
    pub const fn fee_msat(&self) -> u64 {
        self.fee_msat
    }
    #[doc = r" Attributed output index, including a retained zero-value `OP_RETURN`."]
    #[must_use]
    pub const fn output_index(&self) -> Option<u32> {
        self.output_index
    }
}
#[doc = r" Proven construction reason for removed whole-satoshi value."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseOmission {
    #[doc = r" Below the applicable transaction construction dust threshold."]
    Dust,
    #[doc = r" Explicitly selected voluntary output omission."]
    Voluntary,
    #[doc = r" Value sacrificed by a retained zero-value `OP_RETURN` output."]
    OpReturn,
}
#[doc = r" Construction-validated economics, not authentication of source assertions."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedCooperativeClose {
    pub(super) network: Network,
    pub(super) funding_outpoint: OutPoint,
    pub(super) txid: Txid,
    pub(super) sides: [CloseSideAllocation; 2],
    pub(super) fee_payer: CloseSide,
    pub(super) negotiated_fee_sat: u64,
    pub(super) actual_fee_sat: u64,
    pub(super) evidence: [EvidenceRef; 3],
}
impl VerifiedCooperativeClose {
    #[doc = r" Asserted network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }
    #[doc = r" Exact spent channel output."]
    #[must_use]
    pub const fn funding_outpoint(&self) -> OutPoint {
        self.funding_outpoint
    }
    #[doc = r" Historical closing transaction ID."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.txid
    }
    #[doc = r" Peer allocations in supplied funding-key order."]
    #[must_use]
    pub const fn sides(&self) -> &[CloseSideAllocation; 2] {
        &self.sides
    }
    #[doc = r" Peer paying the negotiated fee (other peers may lose dust or rounding)."]
    #[must_use]
    pub const fn fee_payer(&self) -> CloseSide {
        self.fee_payer
    }
    #[doc = r" Negotiated fee before dust, omitted outputs, and millisatoshi rounding."]
    #[must_use]
    pub const fn negotiated_fee_sat(&self) -> u64 {
        self.negotiated_fee_sat
    }
    #[doc = r" Funding value minus all actual output values."]
    #[must_use]
    pub const fn actual_fee_sat(&self) -> u64 {
        self.actual_fee_sat
    }
    #[doc = r" Original references; callers retain the complete inputs durably."]
    #[must_use]
    pub const fn evidence(&self) -> &[EvidenceRef; 3] {
        &self.evidence
    }
}
#[doc = r" Missing or contradictory evidence prevents accepted close economics."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloseReview {
    #[doc = r" Identical outputs cannot be attributed to a unique peer output index."]
    #[error("cooperative closing outputs are ambiguous")]
    AmbiguousOutputs,
    #[doc = r" Work exceeds the fixed four-megabyte per-transaction bound."]
    #[error("closing transaction evidence exceeds resource limits")]
    LimitExceeded,
    #[doc = r" Final channel state still has unresolved protocol obligations."]
    #[error("final channel state is not settled")]
    UnsettledState,
    #[doc = r" Funding transaction, outpoint, or sorted 2-of-2 script does not match."]
    #[error("closing funding evidence mismatch")]
    FundingMismatch,
    #[doc = r" Fee affordability or output arithmetic does not hold."]
    #[error("closing balances or fee are invalid")]
    InvalidAmounts,
    #[doc = r" Scripts or selected output omission violate the supported BOLT rules."]
    #[error("invalid cooperative closing protocol terms")]
    InvalidProtocol,
    #[doc = r" A close output matches neither shutdown script and cannot be the remainder of one side."]
    #[error("cooperative closing transaction has an output that belongs to neither side")]
    TransactionMismatch,
    #[doc = r" A numeric index or value did not fit the integer type required by the protocol."]
    #[error("integer conversion failed: {0}")]
    IntegerConversion(#[from] std::num::TryFromIntError),
}
