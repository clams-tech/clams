#![doc = "Correlation and group keys, review reasons and skip reasons for Lightning reconciliation."]
use super::{
    AmpSetId, BTreeMap, BTreeSet, ConnectionId, CorrelationGroupId, ForwardId, InvoiceId,
    JournalId, Network, PaymentAddress, PaymentHash, PaymentId, SettledForward, SettledInvoice,
    SettledPayment, SettlementCorrelation, SettlementLinkId,
};

pub(super) type PaymentSourceKey = (Network, ConnectionId, PaymentId);
pub(super) type InvoiceSourceKey = (Network, ConnectionId, InvoiceId);
pub(super) type ForwardSourceKey = (Network, ConnectionId, ForwardId);
pub(super) type RoutingClaims = BTreeMap<ForwardSourceKey, Option<u64>>;
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CorrelationKey {
    PaymentHash {
        network: Network,
        payment_hash: PaymentHash,
        group_id: Option<CorrelationGroupId>,
    },
    Amp {
        network: Network,
        set_id: AmpSetId,
        group_id: Option<CorrelationGroupId>,
    },
}
#[doc = r" The stable key of one independently reconciled source or correlation group."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum LightningGroupKey {
    #[doc = r" One protocol correlation group."]
    Settlement {
        #[doc = r" The Bitcoin network."]
        network: Network,
        #[doc = r" Canonical correlation evidence retained for audit."]
        correlation: SettlementCorrelation,
    },
    #[doc = r" One payment source event settled on-chain."]
    PaymentSource {
        #[doc = r" The Bitcoin network."]
        network: Network,
        #[doc = r" The source wallet."]
        wallet: ConnectionId,
        #[doc = r" The source-native payment event ID."]
        id: PaymentId,
    },
    #[doc = r" One invoice source event settled on-chain."]
    InvoiceSource {
        #[doc = r" The Bitcoin network."]
        network: Network,
        #[doc = r" The source wallet."]
        wallet: ConnectionId,
        #[doc = r" The source-native invoice settlement ID."]
        id: InvoiceId,
    },
    #[doc = r" One independently identified forwarding event."]
    Forward {
        #[doc = r" The Bitcoin network."]
        network: Network,
        #[doc = r" The source wallet."]
        wallet: ConnectionId,
        #[doc = r" The source-native forwarding event ID."]
        id: ForwardId,
    },
}
#[doc = r" Why one Lightning group needs review instead of speculative journals."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightningReviewReason {
    #[doc = r" Correlation has both perspectives but no explicit correspondence evidence."]
    AmbiguousCorrelationReuse {
        #[doc = r" Number of distinct payment events."]
        payment_count: usize,
        #[doc = r" Number of distinct invoice settlement events."]
        invoice_count: usize,
    },
    #[doc = "Incomplete correlated evidence prevents unsupported external attribution."]
    IncompleteCorrelatedSettlementEvidence,
    #[doc = r" One group contains several recipient settlements with no exact allocation."]
    AmbiguousRecipientAllocation {
        #[doc = r" Number of distinct payment events."]
        payment_count: usize,
        #[doc = r" Number of distinct invoice settlement events."]
        invoice_count: usize,
    },
    #[doc = r" Owned payment principal and owned recipient gross totals differ, so internal clearing would keep a residual."]
    SettlementValueMismatch {
        #[doc = r" Total paid principal."]
        payment_principal_msats: u64,
        #[doc = r" Total recipient gross settlement."]
        invoice_gross_msats: u64,
    },
    #[doc = r" A fixed invoice settled below its requested gross amount."]
    InvoiceGrossBelowRequested {
        #[doc = r" The source-native invoice settlement ID."]
        invoice_id: InvoiceId,
        #[doc = r" Fixed requested value."]
        requested_msats: u64,
        #[doc = r" Gross value actually settled."]
        gross_msats: u64,
    },
    #[doc = r" Gross settlement contains a deduction with no explicit classification."]
    UnexplainedRecipientDifference {
        #[doc = r" The source-native invoice settlement ID."]
        invoice_id: InvoiceId,
        #[doc = r" Gross value settled by the payer."]
        gross_msats: u64,
        #[doc = r" Net increase in the recipient asset."]
        net_msats: u64,
        #[doc = r" Explicit recipient liquidity fee."]
        liquidity_fee_msats: u64,
    },
    #[doc = r" Summing a settlement group's values overflowed `u64`."]
    SettlementTotalOverflow,
    #[doc = r" An explicit owned-routing reference names no supplied forward."]
    InternalRoutingReferenceMissing {
        #[doc = r" The payment whose evidence could not be resolved."]
        payment_id: PaymentId,
        #[doc = r" The referenced forwarding wallet."]
        forward_wallet: ConnectionId,
        #[doc = r" The referenced forwarding event."]
        forward_id: ForwardId,
    },
    #[doc = r" Explicit claims against one forward exceed its exact earned fee."]
    InternalRoutingClaimExceedsForward {
        #[doc = r" The forwarding wallet."]
        forward_wallet: ConnectionId,
        #[doc = r" The forwarding event."]
        forward_id: ForwardId,
        #[doc = r" Total explicitly claimed as internal."]
        claimed_msats: u64,
        #[doc = r" Exact fee earned by the forward."]
        earned_msats: u64,
    },
    #[doc = r" Summing explicit claims against one forward overflowed `u64`."]
    InternalRoutingClaimTotalOverflow {
        #[doc = r" The forwarding wallet."]
        forward_wallet: ConnectionId,
        #[doc = r" The forwarding event."]
        forward_id: ForwardId,
    },
}
#[doc = r" Why a normalized source event intentionally has no Lightning journal."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightningSkipReason {
    #[doc = r" The invoice or payment actually settled on-chain and belongs to Bitcoin journaling."]
    OnchainSettlement {
        #[doc = r" The paid outpoint proving the settlement rail."]
        paid_outpoint: ::bitcoin::OutPoint,
    },
    #[doc = r" An aggregate forward earned no fee and supplied no leg-level custody or lineage."]
    ZeroFeeAggregateForward,
}
#[doc = r" The established ownership of a source event's economic counterparty."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettlementAttribution {
    #[doc = r" Principal classified as external within the supplied ownership scope."]
    External,
    #[doc = r" Principal moved between the source wallet and these proven owned wallets."]
    OwnedWallets(Vec<ConnectionId>),
    #[doc = r" Another accounting domain explicitly proves the internal counterpart."]
    LinkedInternal(SettlementLinkId),
}
#[doc = r" A source-native Lightning activity ready for independent journal planning."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightningActivity {
    #[doc = r" One outgoing payment source event."]
    Payment {
        #[doc = r" The source fact."]
        payment: SettledPayment,
        #[doc = r" Ownership established without changing source identity."]
        attribution: SettlementAttribution,
        #[doc = r" Routing fee explicitly earned by owned forwarding sources."]
        internal_routing_fee_msats: u64,
    },
    #[doc = r" One incoming invoice settlement source event."]
    Invoice {
        #[doc = r" The source fact."]
        invoice: SettledInvoice,
        #[doc = r" Ownership established without changing source identity."]
        attribution: SettlementAttribution,
    },
    #[doc = r" One forwarding source event."]
    Forward {
        #[doc = r" The source fact."]
        forward: SettledForward,
        #[doc = r" Fee explicitly linked to owned payer events."]
        internal_routing_fee_msats: u64,
    },
}
#[doc = r" One source activity with its source-stable journal identity."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLightningActivity {
    pub(super) journal_id: JournalId,
    pub(super) kind: LightningActivity,
}
impl ResolvedLightningActivity {
    #[doc = r" Returns the source activity and its attribution."]
    #[must_use]
    pub const fn kind(&self) -> &LightningActivity {
        &self.kind
    }

    #[doc = r" Returns the stable journal ID derived from source identity, never correlation."]
    #[must_use]
    pub const fn journal_id(&self) -> &JournalId {
        &self.journal_id
    }
}
#[doc = r" The isolated result for one source or settlement correlation group."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightningReconcileOutcome {
    #[doc = r" Every source event in the group was resolved independently."]
    Resolved {
        #[doc = r" Stable group key."]
        key: LightningGroupKey,
        #[doc = r" Source-native activities, each retaining its own time and journal ID."]
        activities: Vec<ResolvedLightningActivity>,
    },
    #[doc = r" The group cannot be journaled without guessing."]
    NeedsReview {
        #[doc = r" Stable group key."]
        key: LightningGroupKey,
        #[doc = r" Typed reason for review."]
        reason: LightningReviewReason,
    },
    #[doc = r" The group belongs to another settlement rail."]
    Skipped {
        #[doc = r" Stable source key."]
        key: LightningGroupKey,
        #[doc = r" Typed skip reason."]
        reason: LightningSkipReason,
    },
}
impl LightningReconcileOutcome {
    #[doc = r" Returns the stable key used to isolate this outcome."]
    #[must_use]
    pub const fn key(&self) -> &LightningGroupKey {
        match self {
            Self::Resolved { key, .. }
            | Self::NeedsReview { key, .. }
            | Self::Skipped { key, .. } => key,
        }
    }
}
#[derive(Default)]
pub(super) struct SettlementGroup {
    pub(super) payments: Vec<SettledPayment>,
    pub(super) invoices: Vec<SettledInvoice>,
    pub(super) amp_addresses: BTreeSet<PaymentAddress>,
}
