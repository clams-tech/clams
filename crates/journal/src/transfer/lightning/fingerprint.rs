#![doc = "Canonical fingerprint hashing of Lightning transfer endpoint facts."]
use crate::fingerprint_encoding::fingerprint_len_bytes;
use bitcoin::hashes::{HashEngine, sha256};

use super::super::TransferDirection;
use super::input::{
    LightningAssetLocationInput, LightningCorrelationInput, LightningHtlcPartInput,
    LightningMovementFeeInput, LightningPaymentAttemptAmountsInput, LightningSettlementRailInput,
    LightningTransferEndpointInput, LightningTransferSourceInput,
};

pub(super) fn hash_facts(engine: &mut sha256::HashEngine, facts: &LightningTransferEndpointInput) {
    add_str(engine, &facts.asset_id);
    engine.input(&facts.revision.to_be_bytes());
    match &facts.source {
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
            engine.input(&[0]);
            add_common(
                engine,
                [network, id, wallet_id, settled_at],
                correlation,
                rail,
                asset_location,
            );
            engine.input(&principal_msat.to_be_bytes());
            engine.input(&fee_msat.to_be_bytes());
            add_payment_parts(engine, htlc_parts, attempt_amounts);
            engine.input(&fingerprint_len_bytes(internal_routing_fees.len()));
            for fee in internal_routing_fees {
                add_str(engine, &fee.wallet_id);
                add_str(engine, &fee.forward_id);
                engine.input(&fee.amount_msat.to_be_bytes());
            }
            add_option_str(engine, settlement_link.as_deref());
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
            engine.input(&[1]);
            add_common(
                engine,
                [network, id, wallet_id, settled_at],
                correlation,
                rail,
                asset_location,
            );
            add_option_u64(engine, *requested_msat);
            engine.input(&gross_msat.to_be_bytes());
            engine.input(&net_msat.to_be_bytes());
            engine.input(&liquidity_fee_msat.to_be_bytes());
            add_parts(engine, htlc_parts);
            add_option_str(engine, settlement_link.as_deref());
        }
        LightningTransferSourceInput::Movement(movement) => {
            engine.input(&[2]);
            for field in [
                &movement.network,
                &movement.id,
                &movement.wallet_id,
                &movement.settled_at,
            ] {
                add_str(engine, field);
            }
            engine.input(&[match movement.direction {
                TransferDirection::Withdrawal => 0,
                TransferDirection::Deposit => 1,
            }]);
            engine.input(&movement.principal_msat.to_be_bytes());
            engine.input(&movement.fee_msat.to_be_bytes());
            engine.input(&[match movement.fee {
                LightningMovementFeeInput::Fee => 0,
                LightningMovementFeeInput::LiquidityFee => 1,
                LightningMovementFeeInput::OnChainFee => 2,
            }]);
        }
    }
}

fn add_common(
    engine: &mut sha256::HashEngine,
    fields: [&str; 4],
    correlation: &LightningCorrelationInput,
    rail: &LightningSettlementRailInput,
    location: &LightningAssetLocationInput,
) {
    for field in fields {
        add_str(engine, field);
    }
    add_correlation(engine, correlation);
    add_rail(engine, rail);
    add_location(engine, location);
}

fn add_rail(engine: &mut sha256::HashEngine, value: &LightningSettlementRailInput) {
    match value {
        LightningSettlementRailInput::Lightning => engine.input(&[0]),
        LightningSettlementRailInput::Onchain(outpoint) => {
            engine.input(&[1]);
            add_str(engine, outpoint);
        }
    }
}

fn add_correlation(engine: &mut sha256::HashEngine, value: &LightningCorrelationInput) {
    match value {
        LightningCorrelationInput::PaymentHash {
            payment_hash,
            group_id,
        } => {
            engine.input(&[0]);
            add_str(engine, payment_hash);
            add_option_str(engine, group_id.as_deref());
        }
        LightningCorrelationInput::Amp {
            set_id,
            payment_address,
            group_id,
        } => {
            engine.input(&[1]);
            add_str(engine, set_id);
            add_option_str(engine, payment_address.as_deref());
            add_option_str(engine, group_id.as_deref());
        }
    }
}

fn add_parts(engine: &mut sha256::HashEngine, parts: &[LightningHtlcPartInput]) {
    engine.input(&fingerprint_len_bytes(parts.len()));
    for part in parts {
        add_str(engine, &part.channel_id);
        engine.input(&part.htlc_id.to_be_bytes());
        engine.input(&part.principal_msat.to_be_bytes());
        engine.input(&part.fee_msat.to_be_bytes());
        add_option_u64(engine, part.net_msat);
        add_option_str(engine, part.child_payment_hash.as_deref());
        add_option_str(engine, part.funding_outpoint.as_deref());
        match &part.asset_location {
            None => engine.input(&[0]),
            Some(value) => {
                engine.input(&[1]);
                add_location(engine, value);
            }
        }
    }
}

fn add_payment_parts(
    engine: &mut sha256::HashEngine,
    htlc_parts: &[LightningHtlcPartInput],
    attempts: &[LightningPaymentAttemptAmountsInput],
) {
    match (htlc_parts.is_empty(), attempts.is_empty()) {
        (true, true) => engine.input(&[0]),
        (false, true) => {
            engine.input(&[1]);
            add_parts(engine, htlc_parts);
        }
        (true, false) => {
            engine.input(&[2]);
            engine.input(&fingerprint_len_bytes(attempts.len()));
            for attempt in attempts {
                engine.input(&attempt.attempt_id.to_be_bytes());
                engine.input(&attempt.principal_msat.to_be_bytes());
                engine.input(&attempt.fee_msat.to_be_bytes());
                add_option_str(engine, attempt.first_hop_channel.as_deref());
                add_option_str(engine, attempt.first_hop_funding.as_deref());
            }
        }
        (false, false) => engine.input(&[3]),
    }
}

fn add_location(engine: &mut sha256::HashEngine, value: &LightningAssetLocationInput) {
    match value {
        LightningAssetLocationInput::Lightning => engine.input(&[0]),
        LightningAssetLocationInput::ChannelClaim(id) => {
            engine.input(&[1]);
            add_str(engine, id);
        }
    }
}

fn add_str(engine: &mut sha256::HashEngine, value: &str) {
    engine.input(&fingerprint_len_bytes(value.len()));
    engine.input(value.as_bytes());
}

fn add_option_str(engine: &mut sha256::HashEngine, value: Option<&str>) {
    match value {
        None => engine.input(&[0]),
        Some(value) => {
            engine.input(&[1]);
            add_str(engine, value);
        }
    }
}

fn add_option_u64(engine: &mut sha256::HashEngine, value: Option<u64>) {
    match value {
        None => engine.input(&[0]),
        Some(value) => {
            engine.input(&[1]);
            engine.input(&value.to_be_bytes());
        }
    }
}
