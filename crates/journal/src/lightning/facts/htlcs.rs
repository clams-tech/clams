#![doc = "Settlement correlation, rail, asset location and HTLC lineage types."]
use super::{
    AmpSetId, ChannelId, LightningFactsError, OutPoint, PaymentAddress, PaymentHash,
    SettlementCorrelation, SettlementLinkId, fmt, validate_maximum, validate_payment_amounts,
    validate_positive,
};

impl SettlementCorrelation {
    #[doc = r" Returns the AMP set ID, when present."]
    #[must_use]
    pub const fn amp_set_id(&self) -> Option<AmpSetId> {
        match self {
            Self::Amp { set_id, .. } => Some(*set_id),
            Self::PaymentHash { .. } => None,
        }
    }

    #[doc = "Canonical text prefix of a payment-hash settlement correlation key."]
    pub const PAYMENT_HASH_PREFIX: &'static str = "hash:";

    #[doc = r" Returns the observed AMP payment address, when present."]
    #[must_use]
    pub const fn payment_address(&self) -> Option<PaymentAddress> {
        match self {
            Self::Amp {
                payment_address, ..
            } => *payment_address,
            Self::PaymentHash { .. } => None,
        }
    }
}
impl fmt::Display for SettlementCorrelation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PaymentHash {
                payment_hash,
                group_id,
            } => {
                write!(formatter, "{}{payment_hash}", Self::PAYMENT_HASH_PREFIX)?;
                if let Some(group_id) = group_id {
                    write!(formatter, ":group:{group_id}")?;
                }
                Ok(())
            }
            Self::Amp {
                set_id, group_id, ..
            } => {
                write!(formatter, "amp-set:{set_id}")?;
                if let Some(group_id) = group_id {
                    write!(formatter, ":group:{group_id}")?;
                }
                Ok(())
            }
        }
    }
}
impl std::str::FromStr for SettlementCorrelation {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        use bitcoin::hex::FromHex as _;
        let (value, group) = value
            .split_once(":group:")
            .map_or((value, None), |(value, group)| (value, Some(group)));
        let (kind, identity) = value
            .split_once(':')
            .ok_or("settlement correlation kind is missing")?;
        let correlation = match kind {
            "hash" => Self::payment_hash(
                identity
                    .parse::<PaymentHash>()
                    .map_err(|error| error.to_string())?,
            ),
            "amp-set" => Self::amp(AmpSetId::from_bytes(
                <[u8; 32]>::from_hex(identity).map_err(|error| error.to_string())?,
            )),
            _ => return Err("settlement correlation kind is invalid".to_owned()),
        };
        match group {
            Some(group) => Ok(correlation.with_group_id(
                super::CorrelationGroupId::new(group).map_err(|error| error.to_string())?,
            )),
            None => Ok(correlation),
        }
    }
}
#[doc = r" The rail on which the source says settlement actually occurred."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettlementRail {
    #[doc = r" Off-chain settlement through Lightning HTLCs."]
    Lightning,
    #[doc = r" An on-chain invoice fallback, proven by its paid outpoint."]
    Onchain(OutPoint),
}
#[doc = r" The asset claim consumed or created by a settled source event."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettlementAssetLocation {
    #[doc = r" The wallet's aggregate off-chain Lightning balance."]
    Lightning,
    #[doc = r" An explicitly linked on-chain channel/HTLC claim."]
    #[doc = r""]
    #[doc = r" Use this when settlement occurs against a claim established by channel"]
    #[doc = r" lifecycle evidence. A settlement recognized before commitment remains"]
    #[doc = r" [`Self::Lightning`], and the commitment plan performs the later asset"]
    #[doc = r" reclassification instead."]
    ChannelClaim(SettlementLinkId),
}
#[doc = r" Source-provided channel and HTLC identity."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HtlcLineage {
    pub(super) channel_id: ChannelId,
    pub(super) htlc_id: u64,
    pub(super) funding: Option<bitcoin::OutPoint>,
}
impl HtlcLineage {
    #[doc = r" Constructs an HTLC reference from source-native identifiers."]
    #[must_use]
    pub const fn new(channel_id: ChannelId, htlc_id: u64) -> Self {
        Self {
            channel_id,
            htlc_id,
            funding: None,
        }
    }

    pub(crate) const fn with_funding(mut self, funding: Option<bitcoin::OutPoint>) -> Self {
        self.funding = funding;
        self
    }

    #[doc = r" Returns the funding outpoint of the HTLC's channel, when the node reported it."]
    #[must_use]
    pub const fn funding(&self) -> Option<bitcoin::OutPoint> {
        self.funding
    }

    #[doc = r" Returns the source-native channel identifier."]
    #[must_use]
    pub const fn channel_id(&self) -> &ChannelId {
        &self.channel_id
    }

    #[doc = r" Returns the channel-local HTLC identifier."]
    #[must_use]
    pub const fn htlc_id(&self) -> u64 {
        self.htlc_id
    }
}
#[doc = r" One settled outgoing HTLC contribution with exact principal and fee."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaymentHtlcPart {
    pub(super) lineage: HtlcLineage,
    pub(super) principal_msats: u64,
    pub(super) fee_msats: u64,
    pub(super) child_payment_hash: Option<PaymentHash>,
    pub(super) asset_location: Option<SettlementAssetLocation>,
}
impl PaymentHtlcPart {
    #[doc = r" Validates one settled outgoing HTLC contribution."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a monetary validation error for invalid values."]
    pub fn try_new(
        lineage: HtlcLineage,
        principal_msats: u64,
        fee_msats: u64,
        child_payment_hash: Option<PaymentHash>,
    ) -> Result<Self, LightningFactsError> {
        validate_payment_amounts(principal_msats, fee_msats)?;
        Ok(Self {
            lineage,
            principal_msats,
            fee_msats,
            child_payment_hash,
            asset_location: None,
        })
    }

    #[doc = r" Overrides the event-level asset location for this HTLC."]
    #[must_use]
    pub fn with_asset_location(mut self, location: SettlementAssetLocation) -> Self {
        self.asset_location = Some(location);
        self
    }

    #[doc = r" Returns the channel and HTLC identity."]
    #[must_use]
    pub const fn lineage(&self) -> &HtlcLineage {
        &self.lineage
    }

    #[doc = r" Returns the delivered value."]
    #[must_use]
    pub const fn principal_msats(&self) -> u64 {
        self.principal_msats
    }

    #[doc = r" Returns the routing fee incurred by this part."]
    #[must_use]
    pub const fn fee_msats(&self) -> u64 {
        self.fee_msats
    }

    #[doc = r" Returns the AMP child hash, when exposed."]
    #[must_use]
    pub const fn child_payment_hash(&self) -> Option<PaymentHash> {
        self.child_payment_hash
    }

    #[doc = r" Returns explicit per-HTLC custody evidence, if supplied."]
    #[must_use]
    pub const fn asset_location(&self) -> Option<&SettlementAssetLocation> {
        self.asset_location.as_ref()
    }
}
#[doc = r" One settled incoming HTLC contribution to an invoice's gross value."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InvoiceHtlcPart {
    pub(super) lineage: HtlcLineage,
    pub(super) gross_msats: u64,
    pub(super) net_msats: u64,
    pub(super) liquidity_fee_msats: u64,
    pub(super) child_payment_hash: Option<PaymentHash>,
    pub(super) asset_location: Option<SettlementAssetLocation>,
}
impl InvoiceHtlcPart {
    #[doc = r" Validates one settled incoming HTLC contribution."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error when values are out of range or deductions exceed gross."]
    pub fn try_new(
        lineage: HtlcLineage,
        gross_msats: u64,
        net_msats: u64,
        liquidity_fee_msats: u64,
        child_payment_hash: Option<PaymentHash>,
    ) -> Result<Self, LightningFactsError> {
        validate_positive(gross_msats, LightningFactsError::ZeroInvoiceGross)?;
        validate_maximum(gross_msats, |value, maximum_msats| {
            LightningFactsError::InvoiceGrossExceedsMaximum {
                gross_msats: value,
                maximum_msats,
            }
        })?;
        validate_maximum(net_msats, |value, maximum_msats| {
            LightningFactsError::InvoiceNetExceedsMaximum {
                net_msats: value,
                maximum_msats,
            }
        })?;
        validate_maximum(liquidity_fee_msats, |value, maximum_msats| {
            LightningFactsError::LiquidityFeeExceedsMaximum {
                liquidity_fee_msats: value,
                maximum_msats,
            }
        })?;
        let explained = net_msats
            .checked_add(liquidity_fee_msats)
            .ok_or(LightningFactsError::InvoiceGrossCompositionOverflow)?;
        if explained > gross_msats {
            return Err(LightningFactsError::InvoiceDeductionsExceedGross);
        }
        Ok(Self {
            lineage,
            gross_msats,
            net_msats,
            liquidity_fee_msats,
            child_payment_hash,
            asset_location: None,
        })
    }

    #[doc = r" Overrides the event-level asset location for this HTLC."]
    #[must_use]
    pub fn with_asset_location(mut self, location: SettlementAssetLocation) -> Self {
        self.asset_location = Some(location);
        self
    }

    #[doc = r" Returns the channel and HTLC identity."]
    #[must_use]
    pub const fn lineage(&self) -> &HtlcLineage {
        &self.lineage
    }

    #[doc = r" Returns the gross value."]
    #[must_use]
    pub const fn gross_msats(&self) -> u64 {
        self.gross_msats
    }

    #[doc = r" Returns the net asset value created by this HTLC."]
    #[must_use]
    pub const fn net_msats(&self) -> u64 {
        self.net_msats
    }
}
