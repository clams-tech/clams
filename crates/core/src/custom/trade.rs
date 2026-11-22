#![doc = "Composition of custom-source trades."]
use super::{
    CustomCompositionError, CustomCompositionReview as Review, CustomRowComposition,
    CustomStatementContext, CustomTradeContext, review, timestamp,
};
use clams_journal::trade::{
    ManagedTrade, ManagedTradeInput, TradeCharge, TradeChargeKind, TradeGranularity, TradeQuantity,
};
use clams_ledger::Amount;
use clams_source::custom::{CustomMoney, CustomTrade};

pub(super) fn compose(
    value: &CustomTrade,
    source_id: &str,
    context: &CustomStatementContext,
    revision: u64,
) -> Result<CustomRowComposition, super::CustomCompositionError> {
    let Some(binding) = &context.trade else {
        return Ok(review(Review::MissingUsdBinding));
    };
    if !valid_assets(value, binding) {
        return Ok(review(Review::InvalidAssetBinding));
    }
    if !valid_amounts(value) {
        return Ok(review(Review::ContradictoryAmounts));
    }
    let Some(settled_at) = timestamp(value.timestamp) else {
        return Ok(review(Review::InvalidTimestamp));
    };
    let quantity = |money| quantity(money, context);
    let trade = ManagedTrade::try_from(ManagedTradeInput {
        source_id: source_id.to_owned(),
        wallet_id: context.owned_connection.to_string(),
        revision,
        settled_at: settled_at.to_rfc3339(),
        granularity: TradeGranularity::SettledStatementTransaction,
        sold: quantity(value.gross_sold)?,
        bought: quantity(value.gross_bought)?,
        charges: if units(value.fee) == 0 {
            Vec::new()
        } else {
            vec![TradeCharge {
                id: "trade-fee".into(),
                quantity: quantity(value.fee)?,
                kind: TradeChargeKind::Fee,
            }]
        },
    })?;
    Ok(CustomRowComposition::Trade(trade))
}

fn valid_assets(value: &CustomTrade, binding: &CustomTradeContext) -> bool {
    (matches!(value.gross_sold, CustomMoney::BtcMsat(_))
        != matches!(value.gross_bought, CustomMoney::BtcMsat(_)))
        && (same_asset(value.fee, value.gross_sold) || same_asset(value.fee, value.gross_bought))
        && (binding.quote_precision == 2
            || [value.gross_sold, value.gross_bought]
                .iter()
                .all(|money| !matches!(money, CustomMoney::UsdCents(_))))
}

fn valid_amounts(value: &CustomTrade) -> bool {
    if units(value.gross_sold) == 0 || units(value.gross_bought) == 0 {
        return false;
    }
    let sold = units(value.gross_sold).checked_add(if same_asset(value.fee, value.gross_sold) {
        units(value.fee)
    } else {
        0
    });
    let bought =
        units(value.gross_bought).checked_sub(if same_asset(value.fee, value.gross_bought) {
            units(value.fee)
        } else {
            0
        });
    sold.is_some() && bought.is_some()
}

pub(super) const fn units(value: CustomMoney) -> u64 {
    match value {
        CustomMoney::BtcMsat(units)
        | CustomMoney::UsdCents(units)
        | CustomMoney::QuoteMinor(units) => units,
    }
}

fn same_asset(left: CustomMoney, right: CustomMoney) -> bool {
    std::mem::discriminant(&left) == std::mem::discriminant(&right)
}

pub(super) fn quantity(
    money: CustomMoney,
    context: &CustomStatementContext,
) -> Result<TradeQuantity, CustomCompositionError> {
    match money {
        CustomMoney::BtcMsat(value) => Ok(TradeQuantity {
            asset_id: context.bitcoin_asset.to_string(),
            amount: Amount::from_msats(value).to_string(),
            precision: 3,
        }),
        CustomMoney::UsdCents(value) | CustomMoney::QuoteMinor(value) => {
            let binding = context
                .trade
                .as_ref()
                .ok_or(CustomCompositionError::InvalidContext)?;
            Ok(TradeQuantity {
                asset_id: binding.quote_asset.to_string(),
                amount: quote_decimal(value, binding.quote_precision)
                    .ok_or(CustomCompositionError::InvalidContext)?,
                precision: binding.quote_precision,
            })
        }
    }
}

fn quote_decimal(value: u64, precision: u8) -> Option<String> {
    if precision == 0 {
        return Some(value.to_string());
    }
    let scale = 10_u128.checked_pow(u32::from(precision))?;
    let whole = u128::from(value).checked_div(scale)?;
    let fraction = u128::from(value).checked_rem(scale)?;
    let width = usize::from(precision);
    Some(format!("{whole}.{fraction:0width$}"))
}
