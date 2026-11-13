#![doc = "Header fields shared by settled Lightning payments and invoices."]
use super::{
    ConnectionId, DateTime, Network, SettlementAssetLocation, SettlementCorrelation,
    SettlementLinkId, SettlementRail, Utc,
};

#[doc = r" Source identity and routing facts shared by payment and invoice settlements."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SettlementHeader<Id> {
    pub(super) network: Network,
    pub(super) id: Id,
    pub(super) correlation: SettlementCorrelation,
    pub(super) rail: SettlementRail,
    pub(super) asset_location: SettlementAssetLocation,
    pub(super) wallet: ConnectionId,
    pub(super) settled_at: DateTime<Utc>,
    pub(super) settlement_link: Option<SettlementLinkId>,
}

impl<Id> SettlementHeader<Id> {
    pub(super) const fn lightning(
        network: Network,
        id: Id,
        correlation: SettlementCorrelation,
        rail: SettlementRail,
        wallet: ConnectionId,
        settled_at: DateTime<Utc>,
    ) -> Self {
        Self {
            network,
            id,
            correlation,
            rail,
            asset_location: SettlementAssetLocation::Lightning,
            wallet,
            settled_at,
            settlement_link: None,
        }
    }

    pub(super) fn linked(mut self, link: SettlementLinkId) -> Self {
        self.settlement_link = Some(link);
        self
    }

    pub(super) fn located(mut self, location: SettlementAssetLocation) -> Self {
        self.asset_location = location;
        self
    }

    #[doc = r" Returns the Bitcoin network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the source-native settlement ID."]
    #[must_use]
    pub const fn id(&self) -> &Id {
        &self.id
    }

    #[doc = r" Returns protocol correlation evidence."]
    #[must_use]
    pub const fn correlation(&self) -> &SettlementCorrelation {
        &self.correlation
    }

    #[doc = r" Returns the actual settlement rail."]
    #[must_use]
    pub const fn rail(&self) -> SettlementRail {
        self.rail
    }

    #[doc = r" Returns the asset location the settlement creates or consumes."]
    #[must_use]
    pub const fn asset_location(&self) -> &SettlementAssetLocation {
        &self.asset_location
    }

    #[doc = r" Returns the source wallet."]
    #[must_use]
    pub const fn wallet(&self) -> ConnectionId {
        self.wallet
    }

    #[doc = r" Returns the source settlement timestamp."]
    #[must_use]
    pub const fn settled_at(&self) -> DateTime<Utc> {
        self.settled_at
    }

    #[doc = r" Returns the explicit cross-domain settlement link, if any."]
    #[must_use]
    pub const fn settlement_link(&self) -> Option<&SettlementLinkId> {
        self.settlement_link.as_ref()
    }
}
