#![doc = "Composition of River trades with their trade context and asset bindings."]
use super::{
    RiverCompositionError, RiverCompositionReview as Review, RiverRowComposition,
    RiverStatementContext, review, source_id,
};
use clams_journal::trade::{
    ManagedTrade, ManagedTradeInput, TradeCharge, TradeChargeKind, TradeGranularity, TradeQuantity,
};
use clams_ledger::{Amount, AssetId, DateTime, Utc};
use clams_source::river::{RiverMoney, RiverRow, RiverTrade, RiverTradeSide};
use serde::{Deserialize, Serialize};

#[doc = r" Explicit caller assertion of the USD asset that River's cash legs are denominated in."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiverTradeContext {
    #[doc = r" USD asset identity, using dollars with two decimal places."]
    #[serde(with = "super::serde_text")]
    pub usd_asset: AssetId,
}

pub(super) fn compose(
    row: &RiverRow,
    trade: &RiverTrade,
    context: &RiverStatementContext,
    revision: u64,
) -> Result<RiverRowComposition, RiverCompositionError> {
    let source_id = match source_id(row) {
        Ok(source_id) => source_id,
        Err(reason) => return Ok(review(reason)),
    };
    let Some(timestamp) =
        DateTime::<Utc>::from_timestamp(trade.timestamp.seconds(), trade.timestamp.nanoseconds())
    else {
        return Ok(review(Review::InvalidTimestamp));
    };
    let Some(received) = gross_received(trade) else {
        return Ok(review(Review::ContradictoryAmounts));
    };
    let (Some(sold), Some(bought)) = (quantity(trade.sent, context), quantity(received, context))
    else {
        return Ok(review(Review::InvalidTradeBinding));
    };
    let charges = match trade.fee {
        Some(fee) if units(fee) > 0 => {
            let Some(quantity) = quantity(fee, context) else {
                return Ok(review(Review::InvalidTradeBinding));
            };
            vec![TradeCharge {
                id: "trade-fee".into(),
                quantity,
                kind: TradeChargeKind::Fee,
            }]
        }
        _ => Vec::new(),
    };
    let snapshot = ManagedTrade::try_from(ManagedTradeInput {
        source_id,
        wallet_id: context.owned_connection.to_string(),
        revision,
        settled_at: timestamp.to_rfc3339(),
        granularity: TradeGranularity::SettledStatementTransaction,
        sold,
        bought,
        charges,
    })?;
    Ok(RiverRowComposition::Trade(snapshot))
}

#[doc = "River's Received Amount on a sell is net of a USD fee; adds it back, absent on overflow."]
fn gross_received(trade: &RiverTrade) -> Option<RiverMoney> {
    match (trade.side, trade.received, trade.fee) {
        (RiverTradeSide::Sell, RiverMoney::UsdCents(net), Some(RiverMoney::UsdCents(fee))) => {
            net.checked_add(fee).map(RiverMoney::UsdCents)
        }
        _ => Some(trade.received),
    }
}

const fn units(money: RiverMoney) -> u64 {
    match money {
        RiverMoney::BtcMsat(value) | RiverMoney::UsdCents(value) => value,
    }
}

#[doc = r" The money as a quantity of its bound asset; absent when a USD amount has no valid USD binding."]
pub(super) fn quantity(
    money: RiverMoney,
    context: &RiverStatementContext,
) -> Option<TradeQuantity> {
    match money {
        RiverMoney::BtcMsat(value) => Some(TradeQuantity {
            asset_id: context.bitcoin_asset.to_string(),
            amount: Amount::from_msats(value).to_string(),
            precision: 3,
        }),
        RiverMoney::UsdCents(value) => context
            .trade
            .as_ref()
            .filter(|binding| binding.usd_asset != context.bitcoin_asset)
            .map(|binding| TradeQuantity {
                asset_id: binding.usd_asset.to_string(),
                amount: format!("{}.{:02}", value / 100, value % 100),
                precision: 2,
            }),
    }
}
