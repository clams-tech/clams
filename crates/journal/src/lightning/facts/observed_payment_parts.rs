#![doc = "Observed Lightning payment part fact."]
use super::{
    ConnectionId, DateTime, LightningFactsError, Network, PaymentPartId, SettlementAssetLocation,
    Utc, validate_payment_amounts,
};

#[doc = r" One independently observed successful outgoing Lightning payment part."]
#[doc = r""]
#[doc = r" This is partial source evidence. It does not assert that the source exposed"]
#[doc = r" every part of a whole payment, and therefore carries no payment correlation,"]
#[doc = r" aggregate completeness, or counterparty-ownership claim."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObservedPaymentPart {
    network: Network,
    id: PaymentPartId,
    wallet: ConnectionId,
    settled_at: DateTime<Utc>,
    principal_msats: u64,
    fee_msats: u64,
    asset_location: SettlementAssetLocation,
}

impl ObservedPaymentPart {
    #[doc = r" Validates one source-native outgoing payment part."]
    #[doc = r""]
    #[doc = r" `id` must identify this exact part within the source wallet. The caller"]
    #[doc = r" supplies authoritative wallet ownership and the exact custody location"]
    #[doc = r" consumed by the settlement. The constructor does not infer or establish"]
    #[doc = r" a complete payment, invoice correspondence, or an internal counterparty."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns the ordinary payment monetary error for a zero principal, an"]
    #[doc = r" out-of-range amount, or an invalid principal-plus-fee total."]
    pub fn try_new(
        network: Network,
        id: PaymentPartId,
        wallet: ConnectionId,
        settled_at: DateTime<Utc>,
        amounts: crate::lightning::PaymentAmountsMsats,
        asset_location: SettlementAssetLocation,
    ) -> Result<Self, LightningFactsError> {
        validate_payment_amounts(amounts.principal, amounts.fee)?;
        Ok(Self {
            network,
            id,
            wallet,
            settled_at,
            principal_msats: amounts.principal,
            fee_msats: amounts.fee,
            asset_location,
        })
    }

    #[doc = r" Returns the Bitcoin network that scopes the source identity."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the source-native identity of this exact payment part."]
    #[must_use]
    pub const fn id(&self) -> &PaymentPartId {
        &self.id
    }

    #[doc = r" Returns the explicitly owned source wallet."]
    #[must_use]
    pub const fn wallet(&self) -> ConnectionId {
        self.wallet
    }

    #[doc = r" Returns the source settlement timestamp for this part."]
    #[must_use]
    pub const fn settled_at(&self) -> DateTime<Utc> {
        self.settled_at
    }

    #[doc = r" Returns value delivered by this part."]
    #[must_use]
    pub const fn principal_msats(&self) -> u64 {
        self.principal_msats
    }

    #[doc = r" Returns the routing fee paid for this part."]
    #[must_use]
    pub const fn fee_msats(&self) -> u64 {
        self.fee_msats
    }

    #[doc = r" Returns the caller-proven custody location consumed by this part."]
    #[must_use]
    pub const fn asset_location(&self) -> &SettlementAssetLocation {
        &self.asset_location
    }
}
