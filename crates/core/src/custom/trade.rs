#![doc = "Composition of custom-source trades."]
use super::{
    CustomCompositionReview as Review, CustomRowComposition, CustomStatementContext, review,
    timestamp,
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
    if same_asset(value.gross_sold, value.gross_bought)
        || (!same_asset(value.fee, value.gross_sold) && !same_asset(value.fee, value.gross_bought))
    {
        return Ok(review(Review::InvalidAssetBinding));
    }
    if !valid_amounts(value) {
        return Ok(review(Review::ContradictoryAmounts));
    }
    let Some(settled_at) = timestamp(value.timestamp) else {
        return Ok(review(Review::InvalidTimestamp));
    };
    let quantity = |money| quantity(money, context, binding);
    let trade = ManagedTrade::try_from(ManagedTradeInput {
        source_id: source_id.to_owned(),
        wallet_id: context.owned_connection.to_string(),
        revision,
        settled_at: settled_at.to_rfc3339(),
        granularity: TradeGranularity::SettledStatementTransaction,
        sold: quantity(value.gross_sold),
        bought: quantity(value.gross_bought),
        charges: if units(value.fee) == 0 {
            Vec::new()
        } else {
            vec![TradeCharge {
                id: "trade-fee".into(),
                quantity: quantity(value.fee),
                kind: TradeChargeKind::Fee,
            }]
        },
    })?;
    Ok(CustomRowComposition::Trade(trade))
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

const fn units(value: CustomMoney) -> u64 {
    match value {
        CustomMoney::BtcMsat(units) | CustomMoney::UsdCents(units) => units,
    }
}

fn same_asset(left: CustomMoney, right: CustomMoney) -> bool {
    std::mem::discriminant(&left) == std::mem::discriminant(&right)
}

fn quantity(
    money: CustomMoney,
    context: &CustomStatementContext,
    binding: &super::CustomTradeContext,
) -> TradeQuantity {
    match money {
        CustomMoney::BtcMsat(value) => TradeQuantity {
            asset_id: context.bitcoin_asset.to_string(),
            amount: Amount::from_msats(value).to_string(),
            precision: 3,
        },
        CustomMoney::UsdCents(value) => TradeQuantity {
            asset_id: binding.usd_asset.to_string(),
            amount: format!("{}.{:02}", value / 100, value % 100),
            precision: 2,
        },
    }
}
