#![doc = "Binding of resolved Lightning activity to a transfer endpoint source."]
use std::str::FromStr;

use bitcoin::hashes::sha256;
use clams_ledger::{ConnectionId, JournalId};

use super::super::ManagedTransferError;
use super::super::endpoint::{bounded_id, timestamp};
use super::input::{
    BoundLightningSource, LightningAssetLocationInput, LightningCorrelationInput,
    LightningHtlcPartInput, LightningPaymentAttemptAmountsInput, LightningSettlementRailInput,
    LightningTransferSourceInput, MAX_LIGHTNING_TRANSFER_ITEMS,
};
use crate::lightning::{
    AmpSetId, ChannelId, CorrelationGroupId, HtlcLineage, InvoiceAmountsMsats, InvoiceHtlcPart,
    InvoiceId, PaymentAddress, PaymentAmountsMsats, PaymentAttemptAmounts, PaymentHtlcPart,
    PaymentId, SettledInvoice, SettledPayment, SettlementAssetLocation, SettlementCorrelation,
    SettlementRail,
};

pub(super) fn bind_source(
    value: &LightningTransferSourceInput,
) -> Result<BoundLightningSource, ManagedTransferError> {
    match value {
        LightningTransferSourceInput::Payment {
            network,
            id,
            correlation,
            rail,
            asset_location,
            wallet_id,
            settled_at,
            principal_msat,
            fee_msat,
            htlc_parts,
            attempt_amounts,
            internal_routing_fees,
            settlement_link,
        } => {
            validate_common(&CommonValidation {
                network,
                id,
                wallet: wallet_id,
                rail,
                location: asset_location,
                parts: htlc_parts,
                attempts: attempt_amounts,
                link: settlement_link.as_deref(),
                kind: "payment",
            })?;
            if !internal_routing_fees.is_empty() {
                return Err(ManagedTransferError::InvalidEndpoint);
            }
            let payment = SettledPayment::try_new(
                parse_network(network)?,
                PaymentId::new(id).map_err(invalid)?,
                bind_correlation(correlation)?,
                SettlementRail::Lightning,
                wallet_id.parse::<ConnectionId>()?,
                timestamp(settled_at)?,
                PaymentAmountsMsats {
                    principal: *principal_msat,
                    fee: *fee_msat,
                },
            )?;
            with_payment_details(payment, htlc_parts, attempt_amounts)
                .map(BoundLightningSource::Payment)
        }
        LightningTransferSourceInput::Invoice {
            network,
            id,
            correlation,
            rail,
            asset_location,
            wallet_id,
            settled_at,
            requested_msat,
            gross_msat,
            net_msat,
            liquidity_fee_msat,
            htlc_parts,
            settlement_link,
        } => {
            validate_common(&CommonValidation {
                network,
                id,
                wallet: wallet_id,
                rail,
                location: asset_location,
                parts: htlc_parts,
                attempts: &[],
                link: settlement_link.as_deref(),
                kind: "invoice",
            })?;
            let invoice = SettledInvoice::try_new(
                parse_network(network)?,
                InvoiceId::new(id).map_err(invalid)?,
                bind_correlation(correlation)?,
                SettlementRail::Lightning,
                wallet_id.parse::<ConnectionId>()?,
                timestamp(settled_at)?,
                InvoiceAmountsMsats {
                    requested: *requested_msat,
                    gross: *gross_msat,
                    net: *net_msat,
                    liquidity_fee: *liquidity_fee_msat,
                },
            )?;
            with_invoice_parts(invoice, htlc_parts).map(BoundLightningSource::Invoice)
        }
        LightningTransferSourceInput::Movement(_) => Err(ManagedTransferError::InvalidEndpoint),
    }
}

fn with_payment_details(
    mut payment: SettledPayment,
    htlc_parts: &[LightningHtlcPartInput],
    attempt_amounts: &[LightningPaymentAttemptAmountsInput],
) -> Result<SettledPayment, ManagedTransferError> {
    if !htlc_parts.is_empty() {
        payment = payment.try_with_htlc_parts(bind_payment_parts(htlc_parts)?)?;
    }
    if !attempt_amounts.is_empty() {
        payment = payment.try_with_attempt_amounts(bind_attempt_amounts(attempt_amounts)?)?;
    }
    Ok(payment)
}

fn with_invoice_parts(
    mut invoice: SettledInvoice,
    htlc_parts: &[LightningHtlcPartInput],
) -> Result<SettledInvoice, ManagedTransferError> {
    if !htlc_parts.is_empty() {
        invoice = invoice.try_with_htlc_parts(bind_invoice_parts(htlc_parts)?)?;
    }
    if invoice.unexplained_difference_msats() != 0 {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    Ok(invoice)
}

fn parse_network(value: &str) -> Result<bitcoin::Network, ManagedTransferError> {
    value
        .parse()
        .map_err(|error| ManagedTransferError::unparsable("network", &error))
}

fn invalid(error: impl std::fmt::Display) -> ManagedTransferError {
    ManagedTransferError::unparsable("Lightning endpoint field", &error)
}

struct CommonValidation<'a> {
    network: &'a str,
    id: &'a str,
    wallet: &'a str,
    rail: &'a LightningSettlementRailInput,
    location: &'a LightningAssetLocationInput,
    parts: &'a [LightningHtlcPartInput],
    attempts: &'a [LightningPaymentAttemptAmountsInput],
    link: Option<&'a str>,
    kind: &'static str,
}

fn validate_common(input: &CommonValidation<'_>) -> Result<(), ManagedTransferError> {
    bounded_id(input.id)?;
    if input.network.len() > 16
        || input.wallet.len() != 36
        || input
            .parts
            .len()
            .checked_add(input.attempts.len())
            .is_none_or(|count| count > MAX_LIGHTNING_TRANSFER_ITEMS)
        || !matches!(input.rail, LightningSettlementRailInput::Lightning)
        || !matches!(input.location, LightningAssetLocationInput::Lightning)
        || input.link.is_some()
        || input.parts.iter().any(|part| {
            matches!(
                part.asset_location,
                Some(LightningAssetLocationInput::ChannelClaim(_))
            )
        })
    {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    JournalId::new(&format!(
        "lightning:{}:{}:{}:{}",
        input.network, input.kind, input.wallet, input.id
    ))?;
    Ok(())
}

fn bind_attempt_amounts(
    attempts: &[LightningPaymentAttemptAmountsInput],
) -> Result<Vec<PaymentAttemptAmounts>, ManagedTransferError> {
    attempts
        .iter()
        .map(|attempt| {
            let amounts = PaymentAttemptAmounts::try_new(
                attempt.attempt_id,
                attempt.principal_msat,
                attempt.fee_msat,
            )
            .map_err(ManagedTransferError::from)?;
            let amounts = match attempt.first_hop_channel.as_deref() {
                Some(channel) => {
                    amounts.with_first_hop_channel(ChannelId::new(channel).map_err(invalid)?)
                }
                None => amounts,
            };
            Ok(amounts.with_first_hop(outpoint(attempt.first_hop_funding.as_deref())?))
        })
        .collect()
}

fn bind_correlation(
    value: &LightningCorrelationInput,
) -> Result<SettlementCorrelation, ManagedTransferError> {
    let (base, group) = match value {
        LightningCorrelationInput::PaymentHash {
            payment_hash,
            group_id,
        } => (
            SettlementCorrelation::payment_hash(
                sha256::Hash::from_str(payment_hash).map_err(invalid)?,
            ),
            group_id,
        ),
        LightningCorrelationInput::Amp {
            set_id,
            payment_address,
            group_id,
        } => {
            let set = AmpSetId::from_bytes(hex32(set_id)?);
            let address = payment_address
                .as_ref()
                .map(|value| hex32(value))
                .transpose()?;
            let base = address.map_or(SettlementCorrelation::amp(set), |bytes| {
                SettlementCorrelation::amp_with_payment_address(
                    set,
                    PaymentAddress::from_bytes(bytes),
                )
            });
            (base, group_id)
        }
    };
    match group {
        None => Ok(base),
        Some(id) if id.len() <= super::super::MAX_TRANSFER_ID_BYTES => {
            Ok(base.with_group_id(CorrelationGroupId::new(id).map_err(invalid)?))
        }
        Some(_) => Err(ManagedTransferError::InvalidEndpoint),
    }
}

fn bind_payment_parts(
    parts: &[LightningHtlcPartInput],
) -> Result<Vec<PaymentHtlcPart>, ManagedTransferError> {
    parts
        .iter()
        .map(|part| {
            if part.net_msat.is_some() {
                return Err(ManagedTransferError::InvalidEndpoint);
            }
            let mut value = PaymentHtlcPart::try_new(
                lineage(part)?,
                part.principal_msat,
                part.fee_msat,
                child_hash(part.child_payment_hash.as_deref())?,
            )?;
            if part.asset_location == Some(LightningAssetLocationInput::Lightning) {
                value = value.with_asset_location(SettlementAssetLocation::Lightning);
            }
            Ok(value)
        })
        .collect()
}

fn bind_invoice_parts(
    parts: &[LightningHtlcPartInput],
) -> Result<Vec<InvoiceHtlcPart>, ManagedTransferError> {
    parts
        .iter()
        .map(|part| {
            let net = part.net_msat.ok_or(ManagedTransferError::InvalidEndpoint)?;
            if net.checked_add(part.fee_msat) != Some(part.principal_msat) {
                return Err(ManagedTransferError::InvalidEndpoint);
            }
            let mut value = InvoiceHtlcPart::try_new(
                lineage(part)?,
                part.principal_msat,
                net,
                part.fee_msat,
                child_hash(part.child_payment_hash.as_deref())?,
            )?;
            if part.asset_location == Some(LightningAssetLocationInput::Lightning) {
                value = value.with_asset_location(SettlementAssetLocation::Lightning);
            }
            Ok(value)
        })
        .collect()
}

fn child_hash(value: Option<&str>) -> Result<Option<sha256::Hash>, ManagedTransferError> {
    value
        .map(sha256::Hash::from_str)
        .transpose()
        .map_err(invalid)
}

fn lineage(part: &LightningHtlcPartInput) -> Result<HtlcLineage, ManagedTransferError> {
    if part.channel_id.len() > super::super::MAX_TRANSFER_ID_BYTES {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    Ok(HtlcLineage::new(
        ChannelId::new(&part.channel_id).map_err(invalid)?,
        part.htlc_id,
    )
    .with_funding(outpoint(part.funding_outpoint.as_deref())?))
}

fn outpoint(value: Option<&str>) -> Result<Option<bitcoin::OutPoint>, ManagedTransferError> {
    value
        .map(str::parse::<bitcoin::OutPoint>)
        .transpose()
        .map_err(invalid)
}

fn hex32(value: &str) -> Result<[u8; 32], ManagedTransferError> {
    if value.len() != 64 {
        return Err(ManagedTransferError::InvalidEndpoint);
    }
    let mut bytes = [0_u8; 32];
    let (chunks, _) = value.as_bytes().as_chunks::<2>();
    for (chunk, output) in chunks.iter().zip(bytes.iter_mut()) {
        let text = std::str::from_utf8(chunk).map_err(invalid)?;
        *output = u8::from_str_radix(text, 16).map_err(invalid)?;
    }
    Ok(bytes)
}
