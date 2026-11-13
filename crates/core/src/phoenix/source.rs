#![doc = "Maps one typed Phoenix row to the Lightning transfer source it settles as."]

use super::PhoenixStatementContext;
use clams_journal::transfer::{
    LightningAssetLocationInput, LightningCorrelationInput, LightningMovementFeeInput,
    LightningMovementInput, LightningSettlementRailInput, LightningTransferSourceInput,
    TransferDirection,
};
use clams_ledger::{DateTime, Utc};
use clams_source::phoenix::{PhoenixDirection, PhoenixKind, PhoenixPayment};

const MSATS_PER_SAT: u64 = clams_ledger::MSATS_PER_SAT;

struct Amounts {
    magnitude: u64,
    fee: u64,
}

impl Amounts {
    fn of(payment: &PhoenixPayment) -> Option<Self> {
        let mining = payment.mining_fee_sat.checked_mul(MSATS_PER_SAT)?;
        Some(Self {
            magnitude: payment.signed_amount_msat.checked_abs()?.unsigned_abs(),
            fee: payment.service_fee_msat.checked_add(mining)?,
        })
    }
}

#[doc = r" Returns the source a row settles as, or `None` when its amounts cannot be booked."]
pub(super) fn endpoint_source(
    payment: &PhoenixPayment,
    context: &PhoenixStatementContext,
    settled_at: DateTime<Utc>,
) -> Option<LightningTransferSourceInput> {
    let amounts = Amounts::of(payment)?;
    let outgoing = payment.signed_amount_msat < 0;
    if payment.signed_amount_msat == 0 || outgoing != (payment.direction == PhoenixDirection::Sent)
    {
        return None;
    }
    match payment.kind {
        PhoenixKind::LightningSent => {
            let principal = amounts.magnitude.checked_sub(amounts.fee)?;
            let correlation = correlation(payment)?;
            (principal > 0).then(|| {
                payment_source(
                    payment,
                    context,
                    settled_at,
                    principal,
                    amounts.fee,
                    correlation,
                )
            })
        }
        PhoenixKind::LightningReceived => {
            let used = payment.fee_credit_msat.min(0).unsigned_abs();
            let net = amounts.magnitude.checked_sub(used)?;
            let gross = net.checked_add(amounts.fee)?;
            let correlation = correlation(payment)?;
            Some(invoice_source(
                payment,
                context,
                settled_at,
                &InvoiceSplit {
                    gross,
                    net,
                    fee: amounts.fee,
                },
                correlation,
            ))
        }
        kind @ (PhoenixKind::SwapIn
        | PhoenixKind::LegacySwapIn
        | PhoenixKind::LegacyPayToOpen
        | PhoenixKind::SwapOut
        | PhoenixKind::LegacySwapOut
        | PhoenixKind::FeeBumping
        | PhoenixKind::LiquidityPurchase
        | PhoenixKind::ChannelClose) => movement(payment, context, settled_at, kind, &amounts),
    }
}

fn movement(
    payment: &PhoenixPayment,
    context: &PhoenixStatementContext,
    settled_at: DateTime<Utc>,
    kind: PhoenixKind,
    amounts: &Amounts,
) -> Option<LightningTransferSourceInput> {
    let (direction, principal_msat, fee_msat, fee) = match kind {
        PhoenixKind::SwapIn | PhoenixKind::LegacySwapIn => (
            TransferDirection::Deposit,
            amounts.magnitude.checked_add(amounts.fee)?,
            amounts.fee,
            LightningMovementFeeInput::Fee,
        ),
        PhoenixKind::LegacyPayToOpen => (
            TransferDirection::Deposit,
            amounts.magnitude.checked_add(amounts.fee)?,
            amounts.fee,
            LightningMovementFeeInput::LiquidityFee,
        ),
        PhoenixKind::SwapOut | PhoenixKind::LegacySwapOut | PhoenixKind::ChannelClose => (
            TransferDirection::Withdrawal,
            amounts.magnitude.checked_sub(amounts.fee)?,
            amounts.fee,
            LightningMovementFeeInput::Fee,
        ),
        PhoenixKind::FeeBumping => (
            TransferDirection::Withdrawal,
            0,
            amounts.magnitude,
            LightningMovementFeeInput::OnChainFee,
        ),
        PhoenixKind::LiquidityPurchase => (
            TransferDirection::Withdrawal,
            0,
            amounts.magnitude,
            LightningMovementFeeInput::LiquidityFee,
        ),
        PhoenixKind::LightningSent | PhoenixKind::LightningReceived => return None,
    };
    Some(LightningTransferSourceInput::Movement(
        LightningMovementInput {
            network: context.network.to_string(),
            id: payment.id.clone(),
            wallet_id: context.owned_connection.to_string(),
            settled_at: settled_at.to_rfc3339(),
            direction,
            principal_msat,
            fee_msat,
            fee,
        },
    ))
}

fn payment_source(
    payment: &PhoenixPayment,
    context: &PhoenixStatementContext,
    settled_at: DateTime<Utc>,
    principal_msat: u64,
    fee_msat: u64,
    correlation: LightningCorrelationInput,
) -> LightningTransferSourceInput {
    LightningTransferSourceInput::Payment {
        network: context.network.to_string(),
        id: payment.id.clone(),
        correlation,
        rail: LightningSettlementRailInput::Lightning,
        asset_location: LightningAssetLocationInput::Lightning,
        wallet_id: context.owned_connection.to_string(),
        settled_at: settled_at.to_rfc3339(),
        principal_msat,
        fee_msat,
        htlc_parts: Vec::new(),
        attempt_amounts: Vec::new(),
        internal_routing_fees: Vec::new(),
        settlement_link: None,
    }
}

struct InvoiceSplit {
    gross: u64,
    net: u64,
    fee: u64,
}

fn invoice_source(
    payment: &PhoenixPayment,
    context: &PhoenixStatementContext,
    settled_at: DateTime<Utc>,
    split: &InvoiceSplit,
    correlation: LightningCorrelationInput,
) -> LightningTransferSourceInput {
    LightningTransferSourceInput::Invoice {
        network: context.network.to_string(),
        id: payment.id.clone(),
        correlation,
        rail: LightningSettlementRailInput::Lightning,
        asset_location: LightningAssetLocationInput::Lightning,
        wallet_id: context.owned_connection.to_string(),
        settled_at: settled_at.to_rfc3339(),
        requested_msat: None,
        gross_msat: split.gross,
        net_msat: split.net,
        liquidity_fee_msat: split.fee,
        htlc_parts: Vec::new(),
        settlement_link: None,
    }
}

fn correlation(payment: &PhoenixPayment) -> Option<LightningCorrelationInput> {
    Some(LightningCorrelationInput::PaymentHash {
        payment_hash: payment.payment_hash.clone()?,
        group_id: None,
    })
}

pub(super) fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
}

pub(super) fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
