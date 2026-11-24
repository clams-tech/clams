#![doc = "Composition of custom-source trades."]
use super::{
    CustomCompositionError, CustomCompositionReview as Review, CustomRowComposition,
    CustomStatementContext, CustomTradeContext, review, timestamp,
};
use clams_journal::trade::{
    ManagedTrade, ManagedTradeInput, TradeCharge, TradeChargeKind, TradeGranularity, TradeQuantity,
};
use clams_ledger::{Amount, AmountError};
use clams_source::custom::{CustomAssetAmount, CustomMoney, CustomTrade};

pub(super) fn compose(
    value: &CustomTrade,
    source_id: &str,
    context: &CustomStatementContext,
    revision: u64,
) -> Result<CustomRowComposition, CustomCompositionError> {
    if !has_bindings(value, context) {
        return Ok(review(Review::MissingUsdBinding));
    }
    if !valid_assets(value, context) {
        return Ok(review(Review::InvalidAssetBinding));
    }
    if !valid_amounts(value) {
        return Ok(review(Review::ContradictoryAmounts));
    }
    let Some(settled_at) = timestamp(value.timestamp) else {
        return Ok(review(Review::InvalidTimestamp));
    };
    let trade = ManagedTrade::try_from(ManagedTradeInput {
        source_id: source_id.to_owned(),
        wallet_id: context.owned_connection.to_string(),
        revision,
        settled_at: settled_at.to_rfc3339(),
        granularity: TradeGranularity::SettledStatementTransaction,
        sold: quantity(&value.gross_sold, context)?,
        bought: quantity(&value.gross_bought, context)?,
        charges: if value.fee.is_zero() {
            Vec::new()
        } else {
            vec![TradeCharge {
                id: "trade-fee".into(),
                quantity: quantity(&value.fee, context)?,
                kind: TradeChargeKind::Fee,
            }]
        },
    })?;
    Ok(CustomRowComposition::Trade(trade))
}

fn has_bindings(value: &CustomTrade, context: &CustomStatementContext) -> bool {
    [&value.gross_sold, &value.gross_bought, &value.fee]
        .into_iter()
        .all(|money| money.is_bitcoin() || quote_binding(money, context).is_some())
}

fn valid_assets(value: &CustomTrade, context: &CustomStatementContext) -> bool {
    if value.gross_sold.is_bitcoin() == value.gross_bought.is_bitcoin() {
        return false;
    }
    [&value.gross_sold, &value.gross_bought, &value.fee]
        .into_iter()
        .all(|money| valid_money_binding(money, context))
}

pub(super) fn quote_binding<'a>(
    money: &CustomMoney,
    context: &'a CustomStatementContext,
) -> Option<&'a CustomTradeContext> {
    match money {
        CustomMoney::BtcMsat(_) => None,
        CustomMoney::UsdCents(_) | CustomMoney::QuoteMinor(_) => context.trade.as_ref(),
        CustomMoney::Asset(asset) => context
            .quote_assets
            .get(&asset.code)
            .or(context.trade.as_ref()),
    }
}

pub(super) fn valid_money_binding(money: &CustomMoney, context: &CustomStatementContext) -> bool {
    match money {
        CustomMoney::BtcMsat(_) => true,
        CustomMoney::UsdCents(_) => {
            quote_binding(money, context).is_some_and(|binding| binding.quote_precision == 2)
        }
        CustomMoney::QuoteMinor(_) => quote_binding(money, context).is_some(),
        CustomMoney::Asset(asset) => {
            quote_binding(money, context)
                .is_some_and(|binding| binding.quote_precision == asset.precision)
                && parse_asset_amount(asset).is_some()
        }
    }
}

fn valid_amounts(value: &CustomTrade) -> bool {
    if value.gross_sold.is_zero() || value.gross_bought.is_zero() {
        return false;
    }
    let sold_ok = !value.fee.same_asset(&value.gross_sold)
        || checked_same(
            &value.gross_sold,
            &value.fee,
            u64::checked_add,
            Amount::checked_add,
        );
    let bought_ok = !value.fee.same_asset(&value.gross_bought)
        || checked_same(
            &value.gross_bought,
            &value.fee,
            u64::checked_sub,
            Amount::checked_sub,
        );
    sold_ok && bought_ok
}

fn checked_same(
    left: &CustomMoney,
    right: &CustomMoney,
    int_op: fn(u64, u64) -> Option<u64>,
    amount_op: fn(Amount, Amount) -> Result<Amount, AmountError>,
) -> bool {
    match (left, right) {
        (CustomMoney::BtcMsat(a), CustomMoney::BtcMsat(b))
        | (CustomMoney::UsdCents(a), CustomMoney::UsdCents(b))
        | (CustomMoney::QuoteMinor(a), CustomMoney::QuoteMinor(b)) => int_op(*a, *b).is_some(),
        (CustomMoney::Asset(a), CustomMoney::Asset(b)) => parse_asset_amount(a)
            .zip(parse_asset_amount(b))
            .is_some_and(|(left, right)| match amount_op(left, right) {
                Ok(_) => true,
                Err(error) => {
                    let _: AmountError = error;
                    false
                }
            }),
        (
            CustomMoney::BtcMsat(_),
            CustomMoney::UsdCents(_) | CustomMoney::QuoteMinor(_) | CustomMoney::Asset(_),
        )
        | (
            CustomMoney::UsdCents(_),
            CustomMoney::BtcMsat(_) | CustomMoney::QuoteMinor(_) | CustomMoney::Asset(_),
        )
        | (
            CustomMoney::QuoteMinor(_),
            CustomMoney::BtcMsat(_) | CustomMoney::UsdCents(_) | CustomMoney::Asset(_),
        )
        | (
            CustomMoney::Asset(_),
            CustomMoney::BtcMsat(_) | CustomMoney::UsdCents(_) | CustomMoney::QuoteMinor(_),
        ) => false,
    }
}

fn parse_asset_amount(value: &CustomAssetAmount) -> Option<Amount> {
    match Amount::parse(&value.amount, value.precision) {
        Ok(amount) => Some(amount),
        Err(error) => {
            let _: AmountError = error;
            None
        }
    }
}

pub(super) fn quantity(
    money: &CustomMoney,
    context: &CustomStatementContext,
) -> Result<TradeQuantity, CustomCompositionError> {
    match money {
        CustomMoney::BtcMsat(value) => Ok(TradeQuantity {
            asset_id: context.bitcoin_asset.to_string(),
            amount: Amount::from_msats(*value).to_string(),
            precision: 3,
        }),
        CustomMoney::UsdCents(value) | CustomMoney::QuoteMinor(value) => {
            let binding =
                quote_binding(money, context).ok_or(CustomCompositionError::InvalidContext)?;
            Ok(TradeQuantity {
                asset_id: binding.quote_asset.to_string(),
                amount: quote_decimal(*value, binding.quote_precision)
                    .ok_or(CustomCompositionError::InvalidContext)?,
                precision: binding.quote_precision,
            })
        }
        CustomMoney::Asset(asset) => {
            let binding =
                quote_binding(money, context).ok_or(CustomCompositionError::InvalidContext)?;
            let parsed = parse_asset_amount(asset).ok_or(CustomCompositionError::InvalidContext)?;
            Ok(TradeQuantity {
                asset_id: binding.quote_asset.to_string(),
                amount: parsed.to_string(),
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
