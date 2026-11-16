#![doc = "Lightning transfer endpoint input types and their bounds."]
use serde::{Deserialize, Serialize};

use super::super::{ManagedTransferError, TransferDirection};
use crate::lightning::{SettledInvoice, SettledPayment};

#[doc = r" Maximum retained HTLC parts, amount-only attempts or internal routing references per endpoint."]
pub const MAX_LIGHTNING_TRANSFER_ITEMS: usize = 4096;

#[doc = r" Protocol correlation retained without treating it as transfer evidence."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LightningCorrelationInput {
    #[doc = r" Conventional BOLT payment hash and optional accounting group evidence."]
    PaymentHash {
        #[doc = r" Lowercase 32-byte hash in hexadecimal."]
        payment_hash: String,
        #[doc = r" Explicit accounting grouping identity, if supplied by composition."]
        group_id: Option<String>,
    },
    #[doc = r" AMP set identity, optional payment address, and accounting group evidence."]
    Amp {
        #[doc = r" Lowercase 32-byte AMP set ID in hexadecimal."]
        set_id: String,
        #[doc = r" BOLT 11 payment secret/payment address in hexadecimal, if known."]
        payment_address: Option<String>,
        #[doc = r" Explicit accounting grouping identity, if supplied by composition."]
        group_id: Option<String>,
    },
}

#[doc = r" Retained asset location; only aggregate Lightning custody is transferable here."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LightningAssetLocationInput {
    #[doc = r" Aggregate off-chain Lightning balance."]
    Lightning,
    #[doc = r" An existing channel or HTLC claim, retained so validation can reject it."]
    ChannelClaim(String),
}

#[doc = r" Actual settlement rail retained independently from asset custody."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LightningSettlementRailInput {
    #[doc = r" Off-chain settlement through Lightning HTLCs."]
    Lightning,
    #[doc = r" On-chain fallback outpoint, retained so this endpoint can reject it."]
    Onchain(String),
}

#[doc = r" Complete source-provided HTLC contribution."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightningHtlcPartInput {
    #[doc = r" Source-native channel identity."]
    pub channel_id: String,
    #[doc = r" Channel-local HTLC identity."]
    pub htlc_id: u64,
    #[doc = r" Gross payment or invoice contribution."]
    pub principal_msat: u64,
    #[doc = r" Payer routing fee or recipient liquidity fee."]
    pub fee_msat: u64,
    #[doc = r" Net recipient amount; required only for invoice HTLCs."]
    pub net_msat: Option<u64>,
    #[doc = r" AMP child payment hash when exposed by the source."]
    pub child_payment_hash: Option<String>,
    #[doc = r" Explicit per-HTLC custody override, including explicit Lightning custody."]
    pub asset_location: Option<LightningAssetLocationInput>,
    #[doc = r" Funding outpoint (`txid:vout`) of the channel the node says `channel_id` names."]
    pub funding_outpoint: Option<String>,
}

#[doc = r" Source-local payment attempt amounts retained when channel HTLC lineage is"]
#[doc = r" unavailable, with the attempt's first-hop channel when the node reports it."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightningPaymentAttemptAmountsInput {
    #[doc = r" Source-local attempt identity within the containing payment."]
    pub attempt_id: u64,
    #[doc = r" Value delivered by this attempt."]
    pub principal_msat: u64,
    #[doc = r" Fee paid by this attempt."]
    pub fee_msat: u64,
    #[doc = r" Source-native identity of the attempt's first-hop channel."]
    pub first_hop_channel: Option<String>,
    #[doc = r" Funding outpoint (`txid:vout`) of that first-hop channel."]
    pub first_hop_funding: Option<String>,
}

#[doc = r" Retained explicit owned-forward routing reference; transfer endpoints reject any entry."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightningInternalRoutingFeeInput {
    #[doc = r" Wallet that reported the referenced forward."]
    pub wallet_id: String,
    #[doc = r" Source-native forward identity."]
    pub forward_id: String,
    #[doc = r" Exact internally earned fee."]
    pub amount_msat: u64,
}

#[doc = r" Complete supported payment or invoice source snapshot."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LightningTransferSourceInput {
    #[doc = r" Successful outgoing Lightning payment."]
    Payment {
        #[doc = r" Canonical Bitcoin network."]
        network: String,
        #[doc = r" Source-native payment identity."]
        id: String,
        #[doc = r" Protocol correlation lineage."]
        correlation: LightningCorrelationInput,
        #[doc = r" Actual settlement rail."]
        rail: LightningSettlementRailInput,
        #[doc = r" Asset custody consumed by the event."]
        asset_location: LightningAssetLocationInput,
        #[doc = r" Source wallet UUID."]
        wallet_id: String,
        #[doc = r" RFC3339 settlement timestamp."]
        settled_at: String,
        #[doc = r" Value delivered to the recipient."]
        principal_msat: u64,
        #[doc = r" Routing fee paid by the sender."]
        fee_msat: u64,
        #[doc = r" Complete source-provided HTLC parts."]
        htlc_parts: Vec<LightningHtlcPartInput>,
        #[doc = r" Source-local successful attempt amounts without channel lineage."]
        attempt_amounts: Vec<LightningPaymentAttemptAmountsInput>,
        #[doc = r" Explicit internal routing references; must be empty for this boundary."]
        internal_routing_fees: Vec<LightningInternalRoutingFeeInput>,
        #[doc = r" Existing internal settlement link; must be absent for this boundary."]
        settlement_link: Option<String>,
    },
    #[doc = r" Successful incoming Lightning invoice settlement."]
    Invoice {
        #[doc = r" Canonical Bitcoin network."]
        network: String,
        #[doc = r" Source-native invoice settlement identity."]
        id: String,
        #[doc = r" Protocol correlation lineage."]
        correlation: LightningCorrelationInput,
        #[doc = r" Actual settlement rail."]
        rail: LightningSettlementRailInput,
        #[doc = r" Asset custody created by the event."]
        asset_location: LightningAssetLocationInput,
        #[doc = r" Source wallet UUID."]
        wallet_id: String,
        #[doc = r" RFC3339 settlement timestamp."]
        settled_at: String,
        #[doc = r" Fixed requested amount, absent for amountless invoices."]
        requested_msat: Option<u64>,
        #[doc = r" Gross value settled by the payer."]
        gross_msat: u64,
        #[doc = r" Net wallet increase after explicit deductions."]
        net_msat: u64,
        #[doc = r" Explicit recipient liquidity fee."]
        liquidity_fee_msat: u64,
        #[doc = r" Complete source-provided HTLC parts."]
        htlc_parts: Vec<LightningHtlcPartInput>,
        #[doc = r" Existing internal settlement link; must be absent for this boundary."]
        settlement_link: Option<String>,
    },
    #[doc = r" Wallet movement settled without HTLCs, such as an on-chain swap or liquidity purchase."]
    Movement(LightningMovementInput),
}

#[doc = r" Which fee account a movement's fee belongs to."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LightningMovementFeeInput {
    #[doc = r" An ordinary wallet fee."]
    Fee,
    #[doc = r" A fee paid for inbound liquidity."]
    LiquidityFee,
    #[doc = r" A mining fee paid to the Bitcoin network."]
    OnChainFee,
}

#[doc = r" A wallet movement settled without HTLCs, whose counterparty is unknown."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightningMovementInput {
    #[doc = r" Canonical Bitcoin network."]
    pub network: String,
    #[doc = r" Source-native movement identity."]
    pub id: String,
    #[doc = r" Source wallet UUID."]
    pub wallet_id: String,
    #[doc = r" RFC3339 settlement timestamp."]
    pub settled_at: String,
    #[doc = r" Deposit principal is the gross amount before the fee; withdrawal principal excludes the fee."]
    pub direction: TransferDirection,
    #[doc = r" Principal in millisatoshis; zero is a pure withdrawal cost."]
    pub principal_msat: u64,
    #[doc = r" Fee in millisatoshis, withheld from a deposit or added to a withdrawal."]
    pub fee_msat: u64,
    #[doc = r" The fee account the fee belongs to."]
    pub fee: LightningMovementFeeInput,
}

#[doc = r" Complete endpoint snapshot with explicit BTC asset and source revision."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightningTransferEndpointInput {
    #[doc = r" Caller-defined BTC asset UUID."]
    pub asset_id: String,
    #[doc = r" Monotonically increasing caller-owned source revision, starting at one."]
    pub revision: u64,
    #[doc = r" Complete native Lightning source facts."]
    pub source: LightningTransferSourceInput,
}

pub(super) enum BoundLightningSource {
    Payment(SettledPayment),
    Invoice(SettledInvoice),
}

impl LightningTransferSourceInput {
    pub(super) const fn direction(&self) -> TransferDirection {
        match self {
            Self::Payment { .. } => TransferDirection::Withdrawal,
            Self::Invoice { .. } => TransferDirection::Deposit,
            Self::Movement(movement) => movement.direction,
        }
    }

    pub(super) const fn principal_msat(&self) -> u64 {
        match self {
            Self::Payment { principal_msat, .. } => *principal_msat,
            Self::Invoice { gross_msat, .. } => *gross_msat,
            Self::Movement(movement) => movement.principal_msat,
        }
    }

    pub(super) const fn fee_msat(&self) -> u64 {
        match self {
            Self::Payment { fee_msat, .. } => *fee_msat,
            Self::Invoice {
                liquidity_fee_msat, ..
            } => *liquidity_fee_msat,
            Self::Movement(movement) => movement.fee_msat,
        }
    }

    pub(super) fn native_source_id(&self) -> &str {
        match self {
            Self::Payment { id, .. } | Self::Invoice { id, .. } => id,
            Self::Movement(movement) => &movement.id,
        }
    }

    pub(super) fn wallet_id(&self) -> &str {
        match self {
            Self::Payment { wallet_id, .. } | Self::Invoice { wallet_id, .. } => wallet_id,
            Self::Movement(movement) => &movement.wallet_id,
        }
    }

    pub(super) fn network(&self) -> &str {
        match self {
            Self::Payment { network, .. } | Self::Invoice { network, .. } => network,
            Self::Movement(movement) => &movement.network,
        }
    }

    pub(super) fn bind(&self) -> Result<BoundLightningSource, ManagedTransferError> {
        super::bind::bind_source(self)
    }
}
