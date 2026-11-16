#![doc = "Channel party sides and roles."]
use super::{ChannelId, ConnectionId, OutPoint, ResolvedBitcoinTransaction, SettlementLinkId};

#[doc = r" One of the two protocol sides of a channel."]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum PartySide {
    #[doc = r" The first side in caller-stable channel ordering."]
    A,
    #[doc = r" The second side in caller-stable channel ordering."]
    B,
}
impl PartySide {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
        }
    }
}
#[doc = r" Whether a channel side is inside the complete accounting scope."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelParty {
    #[doc = r" The side belongs to an in-scope Lightning wallet and uses the given"]
    #[doc = r" on-chain wallet for this lifecycle event."]
    Owned {
        #[doc = r" Connection whose Lightning balance changes."]
        lightning_wallet: ConnectionId,
        #[doc = r" Connection whose on-chain balance changes."]
        onchain_wallet: ConnectionId,
    },
    #[doc = r" The side is positively established to be outside the accounting scope."]
    External,
    #[doc = r" Scope ownership could not be established."]
    Unknown,
}
impl ChannelParty {
    pub(crate) const fn lightning_wallet(self) -> Option<ConnectionId> {
        match self {
            Self::Owned {
                lightning_wallet, ..
            } => Some(lightning_wallet),
            Self::External | Self::Unknown => None,
        }
    }

    pub(crate) const fn onchain_wallet(self) -> Option<ConnectionId> {
        match self {
            Self::Owned { onchain_wallet, .. } => Some(onchain_wallet),
            Self::External | Self::Unknown => None,
        }
    }
}
#[doc = r" The lifecycle role of a transaction input."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputRole {
    #[doc = r" An ordinary input controlled by the identified on-chain wallet."]
    Wallet(ConnectionId),
    #[doc = r" The current funding output of the identified channel."]
    Funding(ChannelId),
    #[doc = r" A previously recognized local channel claim."]
    Claim {
        #[doc = r" Channel that created the claim."]
        channel_id: ChannelId,
        #[doc = r" Funding outpoint of the channel that created the claim."]
        funding_outpoint: OutPoint,
        #[doc = r" In-scope Lightning wallet that owns the claim."]
        owner: ConnectionId,
        #[doc = r" Script/economic kind of claim."]
        kind: ClaimKind,
        #[doc = r" Stable cross-domain settlement link for HTLC claims. It is absent"]
        #[doc = r" for non-HTLC outputs."]
        settlement_link: Option<SettlementLinkId>,
        #[doc = r" Whether this exact claim principal is currently present in the"]
        #[doc = r" channel-claim account."]
        accounting: ClaimAccounting,
    },
    #[doc = r" A revoked-state output claimed with a justice path. Only"]
    #[doc = r" `recognized_principal_msats` was previously booked as a local claim; the"]
    #[doc = r" remainder is newly recognized penalty income."]
    Penalty {
        #[doc = r" Channel whose revoked state created the output."]
        channel_id: ChannelId,
        #[doc = r" Honest in-scope Lightning wallet receiving the value."]
        beneficiary: ConnectionId,
        #[doc = r" Portion already present in the beneficiary's channel-claim account."]
        recognized_principal_msats: u64,
    },
    #[doc = r" Value positively established outside the complete accounting scope."]
    External,
    #[doc = r" The role remains unresolved."]
    Unknown,
}
#[doc = r" Evidence for one actual transaction input."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDisposition {
    #[doc = r" Exact previous output spent by the transaction."]
    pub previous_output: OutPoint,
    #[doc = r" Normalized lifecycle role."]
    pub role: InputRole,
}
#[doc = r" The lifecycle role of a transaction output."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputRole {
    #[doc = r" An ordinary output controlled by the identified on-chain wallet."]
    Wallet(ConnectionId),
    #[doc = r" A new or replacement funding output for the identified channel."]
    Funding(ChannelId),
    #[doc = r" A local output that remains encumbered or is otherwise tracked as a"]
    #[doc = r" forward-linked channel claim until a later spend."]
    Claim {
        #[doc = r" Channel that created the claim."]
        channel_id: ChannelId,
        #[doc = r" In-scope Lightning wallet that owns the claim."]
        owner: ConnectionId,
        #[doc = r" Script/economic kind of claim."]
        kind: ClaimKind,
        #[doc = r" Stable cross-domain settlement link for HTLC claims. It is carried"]
        #[doc = r" unchanged through second-stage outputs and sweeps."]
        settlement_link: Option<SettlementLinkId>,
        #[doc = r" Whether this exact claim principal is currently present in the"]
        #[doc = r" channel-claim account."]
        accounting: ClaimAccounting,
    },
    #[doc = r" Value positively established outside the complete accounting scope."]
    External,
    #[doc = r" A provably unspendable output, such as an `OP_RETURN` simple-close output."]
    Unspendable,
    #[doc = r" The role remains unresolved."]
    Unknown,
}
#[doc = r" Evidence for one actual transaction output."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDisposition {
    #[doc = r" Actual transaction output index."]
    pub vout: u32,
    #[doc = r" Normalized lifecycle role."]
    pub role: OutputRole,
}
#[doc = r" A forward-linked kind of local channel claim."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClaimKind {
    #[doc = r" CSV-delayed `to_local` principal."]
    DelayedLocal,
    #[doc = r" One-block CSV-delayed `to_remote` principal in an anchor commitment."]
    DelayedRemote,
    #[doc = r" A local offered HTLC output on a commitment transaction."]
    OfferedHtlc,
    #[doc = r" A remote offered HTLC output claimable locally with a preimage."]
    ReceivedHtlc,
    #[doc = r" Delayed output of an HTLC-success transaction."]
    HtlcSuccess,
    #[doc = r" Delayed output of an HTLC-timeout transaction."]
    HtlcTimeout,
    #[doc = r" A keyed local anchor output."]
    LocalAnchor,
    #[doc = r" A shared pay-to-anchor output whose local custody was positively"]
    #[doc = r" established. Its standard value alone is never such evidence."]
    SharedAnchor,
    #[doc = r" Principal retained in a justice/penalty path."]
    PenaltyPrincipal,
}
#[doc = r" Accounting state of an HTLC claim at one exact transaction stage."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClaimAccounting {
    #[doc = r" Principal is present in the channel-claim account and this lifecycle"]
    #[doc = r" stage must move or consume it."]
    Recognized,
    #[doc = r" An inbound peer-funded HTLC remains conditional. The later linked"]
    #[doc = r" invoice settlement recognizes it exactly once."]
    PendingIncoming,
    #[doc = r" A linked outbound payment already consumed the claim principal before"]
    #[doc = r" the remote on-chain spend became known."]
    ConsumedBySettlement,
}
#[doc = r" The economic source to which an exact miner-fee share is charged."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum FeeSource {
    #[doc = r" An ordinary on-chain wallet paid this fee share."]
    Wallet(ConnectionId),
    #[doc = r" An exact aggregate fee charged to this owner's recognized claims across"]
    #[doc = r" channels, without inventing a per-claim allocation. Wallet sponsorship"]
    #[doc = r" remains a separate `Wallet` source. Cannot coexist with per-claim fees"]
    #[doc = r" naming the same owner. All claim inputs must belong to this owner."]
    ClaimOwner(ConnectionId),
    #[doc = r" This fee share was removed from an owned channel balance."]
    Lightning {
        #[doc = r" Channel charged by the transaction."]
        channel_id: ChannelId,
        #[doc = r" Owned Lightning wallet charged by the transaction."]
        owner: ConnectionId,
    },
    #[doc = r" This fee share was removed from a previously recognized claim input."]
    Claim {
        #[doc = r" Channel that created the claim."]
        channel_id: ChannelId,
        #[doc = r" Owned Lightning wallet that held the claim."]
        owner: ConnectionId,
        #[doc = r" Exact claim outpoint spent."]
        previous_output: OutPoint,
    },
    #[doc = r" An out-of-scope peer paid this share."]
    External,
    #[doc = r" The payer cannot be proved."]
    Unknown,
}
#[doc = r" Exact allocation of part of an actual transaction's miner fee."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeeAllocation {
    #[doc = r" Economic source charged."]
    pub source: FeeSource,
    #[doc = r" Whether this part is an ordinary transaction fee or value lost through"]
    #[doc = r" protocol flooring, dust trimming, or output omission."]
    pub treatment: FeeTreatment,
    #[doc = r" Exact economic share in millisatoshis. Shares may be sub-satoshi when"]
    #[doc = r" separate parties' rounding losses combine into a whole on-chain fee."]
    pub amount_msats: u64,
}
#[doc = r" Accounting treatment for value included in the actual on-chain fee."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FeeTreatment {
    #[doc = r" Deliberate transaction or package fee."]
    Mining,
    #[doc = r" Actual miner-fee value caused by rounding, dust trimming, or sacrificed"]
    #[doc = r" output principal (including a zero-valued simple-close `OP_RETURN`),"]
    #[doc = r" rather than the selected feerate. This remains a fee posting; the"]
    #[doc = r" treatment preserves its economic cause."]
    Burn,
}
#[doc = r" A complete Bitcoin transaction with exhaustive, evidence-backed channel"]
#[doc = r" dispositions and exact fee allocation."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelTransaction {
    pub(super) transaction: ResolvedBitcoinTransaction,
    pub(super) inputs: Vec<InputDisposition>,
    pub(super) outputs: Vec<OutputDisposition>,
    pub(super) fee_allocations: Vec<FeeAllocation>,
    pub(super) fee_sats: Option<u64>,
}
