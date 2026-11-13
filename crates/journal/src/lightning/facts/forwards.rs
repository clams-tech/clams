#![doc = "Settled Lightning forward fact with HTLC lineage and asset locations."]
use super::{
    ConnectionId, DateTime, ForwardId, HtlcLineage, LightningFactsError, Network,
    SettlementAssetLocation, Utc, source_journal_id, validate_maximum, validate_positive,
};
use clams_ledger::JournalId;

#[doc = r" One complete successful Lightning forwarding event."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SettledForward {
    pub(super) network: Network,
    pub(super) id: ForwardId,
    pub(super) wallet: ConnectionId,
    pub(super) settled_at: DateTime<Utc>,
    pub(super) incoming_msats: u64,
    pub(super) outgoing_msats: u64,
    pub(super) incoming_asset_location: SettlementAssetLocation,
    pub(super) outgoing_asset_location: SettlementAssetLocation,
    pub(super) incoming_htlc: Option<HtlcLineage>,
    pub(super) outgoing_htlc: Option<HtlcLineage>,
    journal_id: JournalId,
}
impl SettledForward {
    #[doc = r" Validates a complete settled forwarding event."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a monetary validation error for invalid gross flows."]
    pub fn try_new(
        network: Network,
        id: ForwardId,
        wallet: ConnectionId,
        settled_at: DateTime<Utc>,
        incoming_msats: u64,
        outgoing_msats: u64,
    ) -> Result<Self, LightningFactsError> {
        validate_positive(incoming_msats, LightningFactsError::ZeroForwardIncoming)?;
        validate_positive(outgoing_msats, LightningFactsError::ZeroForwardOutgoing)?;
        validate_maximum(incoming_msats, |value, maximum_msats| {
            LightningFactsError::ForwardIncomingExceedsMaximum {
                incoming_msats: value,
                maximum_msats,
            }
        })?;
        validate_maximum(outgoing_msats, |value, maximum_msats| {
            LightningFactsError::ForwardOutgoingExceedsMaximum {
                outgoing_msats: value,
                maximum_msats,
            }
        })?;
        if outgoing_msats > incoming_msats {
            return Err(LightningFactsError::ForwardOutgoingExceedsIncoming);
        }
        let journal_id = source_journal_id(network, "forward", wallet, id.as_str())?;
        Ok(Self {
            network,
            id,
            wallet,
            settled_at,
            incoming_msats,
            outgoing_msats,
            incoming_asset_location: SettlementAssetLocation::Lightning,
            outgoing_asset_location: SettlementAssetLocation::Lightning,
            incoming_htlc: None,
            outgoing_htlc: None,
            journal_id,
        })
    }

    pub(in crate::lightning) const fn journal_id(&self) -> &JournalId {
        &self.journal_id
    }

    #[doc = r" Attaches source-provided incoming and outgoing HTLC lineage."]
    #[must_use]
    pub fn with_htlc_lineage(mut self, incoming: HtlcLineage, outgoing: HtlcLineage) -> Self {
        self.incoming_htlc = Some(incoming);
        self.outgoing_htlc = Some(outgoing);
        self
    }

    #[doc = r" Supplies independent custody evidence for the incoming and outgoing legs."]
    #[doc = r""]
    #[doc = r" Aggregate sources default both legs to [`SettlementAssetLocation::Lightning`]."]
    #[doc = r" Callers must explicitly identify each on-chain claim; custody is never"]
    #[doc = r" inferred from amounts, timestamps, or other batch observations."]
    #[must_use]
    pub fn with_asset_locations(
        mut self,
        incoming: SettlementAssetLocation,
        outgoing: SettlementAssetLocation,
    ) -> Self {
        self.incoming_asset_location = incoming;
        self.outgoing_asset_location = outgoing;
        self
    }

    #[doc = r" Returns the Bitcoin network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the source-native forwarding ID."]
    #[must_use]
    pub const fn id(&self) -> &ForwardId {
        &self.id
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

    #[doc = r" Returns gross incoming value."]
    #[must_use]
    pub const fn incoming_msats(&self) -> u64 {
        self.incoming_msats
    }

    #[doc = r" Returns gross outgoing value."]
    #[must_use]
    pub const fn outgoing_msats(&self) -> u64 {
        self.outgoing_msats
    }

    #[doc = r" Returns custody of the incoming gross leg."]
    #[must_use]
    pub const fn incoming_asset_location(&self) -> &SettlementAssetLocation {
        &self.incoming_asset_location
    }

    #[doc = r" Returns custody of the outgoing gross leg."]
    #[must_use]
    pub const fn outgoing_asset_location(&self) -> &SettlementAssetLocation {
        &self.outgoing_asset_location
    }

    pub(crate) const fn has_explicit_leg_evidence(&self) -> bool {
        self.incoming_htlc.is_some()
            || self.outgoing_htlc.is_some()
            || !matches!(
                self.incoming_asset_location,
                SettlementAssetLocation::Lightning
            )
            || !matches!(
                self.outgoing_asset_location,
                SettlementAssetLocation::Lightning
            )
    }

    #[doc = r" Returns exact earned routing fee."]
    #[must_use]
    pub const fn earned_fee_msats(&self) -> u64 {
        self.incoming_msats.saturating_sub(self.outgoing_msats)
    }

    #[doc = r" Returns incoming HTLC lineage when supplied."]
    #[must_use]
    pub const fn incoming_htlc(&self) -> Option<&HtlcLineage> {
        self.incoming_htlc.as_ref()
    }

    #[doc = r" Returns outgoing HTLC lineage when supplied."]
    #[must_use]
    pub const fn outgoing_htlc(&self) -> Option<&HtlcLineage> {
        self.outgoing_htlc.as_ref()
    }
}
