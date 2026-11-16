#![doc = "Capture of resolved Lightning activity into transfer endpoint input facts."]
use bitcoin::hashes::sha256;
use clams_ledger::AssetId;

use super::super::ManagedTransferError;
use super::activity_source;
use super::input::{
    LightningAssetLocationInput, LightningCorrelationInput, LightningHtlcPartInput,
    LightningPaymentAttemptAmountsInput, LightningSettlementRailInput,
    LightningTransferEndpointInput, LightningTransferSourceInput,
};
use crate::lightning::{
    HtlcLineage, LightningActivity, ResolvedLightningActivity, SettledInvoice, SettledPayment,
    SettlementAssetLocation, SettlementCorrelation, SettlementRail,
};

impl LightningTransferEndpointInput {
    pub(super) fn try_from_resolved(
        resolved: &ResolvedLightningActivity,
        asset: AssetId,
        revision: u64,
    ) -> Result<Self, ManagedTransferError> {
        if revision == 0 {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        let activity = activity_source(resolved)?;
        preflight(activity)?;
        let source = match activity {
            LightningActivity::Payment { payment, .. } => payment_input(payment)?,
            LightningActivity::Invoice { invoice, .. } => invoice_input(invoice)?,
            LightningActivity::Forward { .. } => return Err(ManagedTransferError::InvalidEndpoint),
        };
        let candidate = Self {
            asset_id: asset.to_string(),
            revision,
            source,
        };
        candidate.source.bind()?;
        Ok(candidate)
    }

    pub(super) fn asset(&self) -> Result<AssetId, ManagedTransferError> {
        if self.revision == 0 || self.asset_id.len() != 36 {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        Ok(self.asset_id.parse()?)
    }
}

fn correlation_input(value: &SettlementCorrelation) -> LightningCorrelationInput {
    match value {
        SettlementCorrelation::PaymentHash {
            payment_hash,
            group_id,
        } => LightningCorrelationInput::PaymentHash {
            payment_hash: payment_hash.to_string(),
            group_id: group_id.as_ref().map(ToString::to_string),
        },
        SettlementCorrelation::Amp {
            set_id,
            payment_address,
            group_id,
        } => LightningCorrelationInput::Amp {
            set_id: set_id.to_string(),
            payment_address: payment_address.map(|address| address.to_string()),
            group_id: group_id.as_ref().map(ToString::to_string),
        },
    }
}

fn preflight(activity: &LightningActivity) -> Result<(), ManagedTransferError> {
    match activity {
        LightningActivity::Payment { payment, .. } => {
            bounded_native(
                payment.id().as_str(),
                payment.correlation(),
                payment
                    .htlc_parts()
                    .len()
                    .checked_add(payment.attempt_amounts().len())
                    .ok_or(ManagedTransferError::InvalidEndpoint)?,
            )?;
            for part in payment.htlc_parts() {
                bounded_part(part.lineage(), part.asset_location())?;
            }
        }
        LightningActivity::Invoice { invoice, .. } => {
            bounded_native(
                invoice.id().as_str(),
                invoice.correlation(),
                invoice.htlc_parts().len(),
            )?;
            for part in invoice.htlc_parts() {
                bounded_part(part.lineage(), part.asset_location())?;
            }
        }
        LightningActivity::Forward { .. } => return Err(ManagedTransferError::InvalidEndpoint),
    }
    Ok(())
}

fn bounded_native(
    id: &str,
    correlation: &SettlementCorrelation,
    parts: usize,
) -> Result<(), ManagedTransferError> {
    if id.len() > super::super::MAX_TRANSFER_ID_BYTES
        || parts > super::input::MAX_LIGHTNING_TRANSFER_ITEMS
        || correlation
            .group_id()
            .is_some_and(|id| id.as_str().len() > super::super::MAX_TRANSFER_ID_BYTES)
    {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    Ok(())
}

fn bounded_part(
    lineage: &HtlcLineage,
    location: Option<&SettlementAssetLocation>,
) -> Result<(), ManagedTransferError> {
    if lineage.channel_id().as_str().len() > super::super::MAX_TRANSFER_ID_BYTES
        || matches!(location, Some(SettlementAssetLocation::ChannelClaim(_)))
    {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    Ok(())
}

fn part_input(
    lineage: &HtlcLineage,
    principal_msat: u64,
    fee_msat: u64,
    net_msat: Option<u64>,
    child_hash: Option<sha256::Hash>,
    location: Option<&SettlementAssetLocation>,
) -> LightningHtlcPartInput {
    LightningHtlcPartInput {
        channel_id: lineage.channel_id().to_string(),
        htlc_id: lineage.htlc_id(),
        principal_msat,
        fee_msat,
        net_msat,
        child_payment_hash: child_hash.map(|hash| hash.to_string()),
        asset_location: location.map(location_input),
        funding_outpoint: lineage.funding().map(|funding| funding.to_string()),
    }
}

fn location_input(value: &SettlementAssetLocation) -> LightningAssetLocationInput {
    match value {
        SettlementAssetLocation::Lightning => LightningAssetLocationInput::Lightning,
        SettlementAssetLocation::ChannelClaim(link) => {
            LightningAssetLocationInput::ChannelClaim(link.to_string())
        }
    }
}

fn payment_input(
    value: &SettledPayment,
) -> Result<LightningTransferSourceInput, ManagedTransferError> {
    if value.rail() != SettlementRail::Lightning
        || value.asset_location() != &SettlementAssetLocation::Lightning
        || value.settlement_link().is_some()
        || !value.internal_routing_fees().is_empty()
    {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    let htlc_parts = value
        .htlc_parts()
        .iter()
        .map(|part| {
            part_input(
                part.lineage(),
                part.principal_msats(),
                part.fee_msats(),
                None,
                part.child_payment_hash(),
                part.asset_location(),
            )
        })
        .collect();
    let attempt_amounts = value
        .attempt_amounts()
        .iter()
        .map(|attempt| LightningPaymentAttemptAmountsInput {
            attempt_id: attempt.attempt_id(),
            principal_msat: attempt.principal_msats(),
            fee_msat: attempt.fee_msats(),
            first_hop_channel: attempt.first_hop_channel().map(ToString::to_string),
            first_hop_funding: attempt.first_hop().map(|funding| funding.to_string()),
        })
        .collect();
    Ok(LightningTransferSourceInput::Payment {
        network: value.network().to_string(),
        id: value.id().to_string(),
        correlation: correlation_input(value.correlation()),
        rail: LightningSettlementRailInput::Lightning,
        asset_location: LightningAssetLocationInput::Lightning,
        wallet_id: value.wallet().to_string(),
        settled_at: value.settled_at().to_rfc3339(),
        principal_msat: value.principal_msats(),
        fee_msat: value.fee_msats(),
        htlc_parts,
        attempt_amounts,
        internal_routing_fees: Vec::new(),
        settlement_link: None,
    })
}

fn invoice_input(
    value: &SettledInvoice,
) -> Result<LightningTransferSourceInput, ManagedTransferError> {
    if value.rail() != SettlementRail::Lightning
        || value.asset_location() != &SettlementAssetLocation::Lightning
        || value.settlement_link().is_some()
        || value.unexplained_difference_msats() != 0
    {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    let htlc_parts = value
        .htlc_parts()
        .iter()
        .map(|part| {
            part_input(
                part.lineage(),
                part.gross_msats(),
                part.liquidity_fee_msats(),
                Some(part.net_msats()),
                part.child_payment_hash(),
                part.asset_location(),
            )
        })
        .collect();
    Ok(LightningTransferSourceInput::Invoice {
        network: value.network().to_string(),
        id: value.id().to_string(),
        correlation: correlation_input(value.correlation()),
        rail: LightningSettlementRailInput::Lightning,
        asset_location: LightningAssetLocationInput::Lightning,
        wallet_id: value.wallet().to_string(),
        settled_at: value.settled_at().to_rfc3339(),
        requested_msat: value.requested_msats(),
        gross_msat: value.gross_msats(),
        net_msat: value.net_msats(),
        liquidity_fee_msat: value.liquidity_fee_msats(),
        htlc_parts,
        settlement_link: None,
    })
}
