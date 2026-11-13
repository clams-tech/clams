#![doc = "Channel close facts: kind, party allocations and the close itself."]
use super::{ChannelId, ChannelParty, ChannelTransaction, OutPoint, PartySide};

#[doc = r" Cooperative or unilateral funding-output resolution."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseKind {
    #[doc = r" Legacy `closing_signed` cooperative close; the given side was the funder"]
    #[doc = r" and protocol fee payer."]
    CooperativeLegacy {
        #[doc = r" Side that opened the legacy channel and pays the closing fee."]
        funder: PartySide,
    },
    #[doc = r" `option_simple_close`; the given side was the closer and protocol fee payer."]
    CooperativeSimple {
        #[doc = r" Side that initiated the simple close and pays the closing fee."]
        closer: PartySide,
    },
    #[doc = r" The indicated side published its current commitment transaction."]
    Commitment {
        #[doc = r" Side whose commitment was published."]
        publisher: PartySide,
        #[doc = r" Side whose channel balance funds the BOLT 3 commitment fee."]
        funder: PartySide,
    },
    #[doc = r" The indicated side published a revoked commitment transaction."]
    RevokedCommitment {
        #[doc = r" Breaching side whose revoked commitment was published."]
        publisher: PartySide,
        #[doc = r" Side whose channel balance funds the BOLT 3 commitment fee."]
        funder: PartySide,
    },
}
#[doc = r" Exact destination of part of an owned closing balance."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseAllocation {
    #[doc = r" Direct, unencumbered wallet output in the close transaction."]
    WalletOutput {
        #[doc = r" Transaction output index receiving the unencumbered value."]
        vout: u32,
    },
    #[doc = r" Direct output positively established to belong to the out-of-scope side."]
    ExternalOutput {
        #[doc = r" Transaction output index receiving the external value."]
        vout: u32,
    },
    #[doc = r" Forward-linked encumbered claim output in the close transaction."]
    ClaimOutput {
        #[doc = r" Transaction output index creating the forward-linked claim."]
        vout: u32,
    },
    #[doc = r" An owned offered HTLC that remains the funding side's recognized claim"]
    #[doc = r" until linked payment and invoice settlements transfer it to another"]
    #[doc = r" in-scope beneficiary."]
    ConditionalClaimOutput {
        #[doc = r" Transaction output index creating the conditional claim."]
        vout: u32,
        #[doc = r" In-scope side that receives the claim if the HTLC settles."]
        beneficiary: PartySide,
    },
    #[doc = r" A claim output whose economic funding side differs from its beneficiary."]
    #[doc = r" This covers both BOLT 3 anchors being charged to the funder."]
    FundedClaimOutput {
        #[doc = r" Transaction output index creating the claim or external output."]
        vout: u32,
        #[doc = r" Side that can claim the output."]
        beneficiary: PartySide,
    },
    #[doc = r" One side's exact contribution to a BOLT 3 `shared_anchor` output. Every"]
    #[doc = r" contribution naming the same output is combined and must reproduce its"]
    #[doc = r" actual value exactly; the beneficiary claim is recognized only once."]
    SharedClaimOutputContribution {
        #[doc = r" Transaction output index of the shared anchor."]
        vout: u32,
        #[doc = r" In-scope side assigned custody of the shared anchor claim."]
        beneficiary: PartySide,
        #[doc = r" Exact share removed from this side's closing balance."]
        amount_msats: u64,
    },
    #[doc = r" Conditional inbound HTLC evidence funded by an external peer. It is"]
    #[doc = r" excluded from settled closing balances and creates no asset until the"]
    #[doc = r" linked invoice settlement recognizes it."]
    PendingIncomingClaimOutput {
        #[doc = r" Transaction output index carrying the conditional HTLC."]
        vout: u32,
        #[doc = r" In-scope side that can claim the output after settlement."]
        beneficiary: PartySide,
    },
    #[doc = r" A positive-value output proven unspendable. Unlike a trimmed output,"]
    #[doc = r" this value remains in the transaction and is therefore a burn rather"]
    #[doc = r" than part of its miner fee."]
    UnspendableOutput {
        #[doc = r" Transaction output index carrying the lost value."]
        vout: u32,
    },
    #[doc = r" Whole-satoshi share of the close/commitment transaction miner fee."]
    MinerFee {
        #[doc = r" Exact whole-satoshi share charged to this side."]
        amount_sats: u64,
    },
    #[doc = r" Principal sacrificed by omitting a non-dust output or setting a simple"]
    #[doc = r" close `OP_RETURN` output to zero. Included in the actual miner fee, but"]
    #[doc = r" separate from the negotiated protocol fee and from positive output burns."]
    OmittedOutputFee {
        #[doc = r" Exact whole-satoshi principal sacrificed by this side."]
        amount_sats: u64,
    },
    #[doc = r" Explicit msat-to-sat floor loss included in the transaction's miner fee."]
    RoundingLoss {
        #[doc = r" Exact sub-satoshi value discarded by protocol conversion."]
        amount_msats: u64,
    },
    #[doc = r" Explicit whole-satoshi dust trimming included in the transaction's"]
    #[doc = r" miner fee."]
    DustLoss {
        #[doc = r" Exact whole-satoshi value omitted from transaction outputs."]
        amount_sats: u64,
    },
}
#[doc = r" One in-scope side's exact economic close allocation."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseParty {
    #[doc = r" Stable channel side."]
    pub side: PartySide,
    #[doc = r" Owned side. External and unknown sides do not have local close postings."]
    pub party: ChannelParty,
    #[doc = r" Destinations of this side's closing balance."]
    pub allocations: Vec<CloseAllocation>,
}
#[doc = r" Complete resolution of one channel funding outpoint."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelClose {
    #[doc = r" Stable channel identity."]
    pub channel_id: ChannelId,
    #[doc = r" Funding outpoint spent by the close transaction."]
    pub funding_outpoint: OutPoint,
    #[doc = r" Funding output value."]
    pub capacity_sats: u64,
    #[doc = r" Cooperative or commitment close protocol."]
    pub kind: CloseKind,
    #[doc = r" Complete transaction evidence."]
    pub transaction: ChannelTransaction,
    #[doc = r" Both sides' pre-resolution economic balances and exact destinations."]
    pub parties: Vec<CloseParty>,
}
