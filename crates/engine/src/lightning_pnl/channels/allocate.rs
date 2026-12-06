#![doc = "Partitions effective report amounts by exact source channel legs and leaves the remainder unattributed."]

use super::Channels;
use crate::JournalReadError;
use bitcoin::OutPoint;
use clams_ledger::EntrySide;
use clams_reports::lightning_profitability::{ProfitComponent, ProfitEvent, ProfitKind};
use clams_reports::time_weighted::BalanceEvent;
use clams_storage_sqlite::JournalChannelFacts;
use clams_storage_sqlite::LndHtlc;
use std::collections::BTreeMap;

type Target = Option<OutPoint>;

pub(super) fn profit(
    channels: &Channels,
    event: &ProfitEvent,
    legs: &JournalChannelFacts,
    transaction: Option<OutPoint>,
) -> BTreeMap<Target, Vec<ProfitComponent>> {
    let mut result: BTreeMap<Target, Vec<ProfitComponent>> = BTreeMap::new();
    for component in &event.components {
        if component.kind == ProfitKind::NoProfit {
            continue;
        }
        let target = if matches!(
            component.kind,
            ProfitKind::Unresolved | ProfitKind::UnattributedLifecycleCost
        ) {
            None
        } else if component.kind == ProfitKind::RoutingIncome {
            unique(channels, &legs.outgoing)
        } else {
            transaction
                .or_else(|| unique(channels, &legs.outgoing))
                .or_else(|| unique(channels, &legs.incoming))
        };
        result.entry(target).or_default().push(component.clone());
    }
    result
}

pub(super) fn capital(
    channels: &Channels,
    event: &BalanceEvent,
    legs: &JournalChannelFacts,
    transaction: Option<OutPoint>,
    direct_capitals: &BTreeMap<OutPoint, i128>,
) -> Result<BTreeMap<Target, i128>, JournalReadError> {
    let mut result = BTreeMap::new();
    if event.changes.is_empty() {
        return Ok(result);
    }
    let mut remainder = 0_i128;
    for change in &event.changes {
        let amount = change.amount.value().mantissa();
        add(
            &mut remainder,
            if change.side == EntrySide::Debit {
                amount
            } else {
                amount.checked_neg().ok_or_else(overflow)?
            },
        )?;
    }
    for (outpoint, amount) in direct_capitals {
        if *amount != 0 {
            add(result.entry(Some(*outpoint)).or_default(), *amount)?;
            add(&mut remainder, amount.checked_neg().ok_or_else(overflow)?)?;
        }
    }
    if remainder == 0 {
        return Ok(result);
    }
    if let Some(target) = transaction {
        add(result.entry(Some(target)).or_default(), remainder)?;
        return Ok(result);
    }
    for (side, legs) in [(1_i128, &legs.incoming), (-1, &legs.outgoing)] {
        for leg in legs {
            let amount = side
                .checked_mul(i128::from(leg.amount_msat))
                .ok_or_else(overflow)?;
            add(
                result.entry(channels.alias(&leg.channel_id)).or_default(),
                amount,
            )?;
            add(&mut remainder, amount.checked_neg().ok_or_else(overflow)?)?;
        }
    }
    add(result.entry(None).or_default(), remainder)?;
    Ok(result)
}

fn unique(channels: &Channels, legs: &[LndHtlc]) -> Option<OutPoint> {
    let first = channels.alias(&legs.first()?.channel_id)?;
    legs.iter()
        .all(|leg| channels.alias(&leg.channel_id) == Some(first))
        .then_some(first)
}

fn add(value: &mut i128, amount: i128) -> Result<(), JournalReadError> {
    *value = value.checked_add(amount).ok_or_else(overflow)?;
    Ok(())
}
fn overflow() -> JournalReadError {
    super::super::calculation(clams_reports::time_weighted::BalanceError::Overflow)
}
