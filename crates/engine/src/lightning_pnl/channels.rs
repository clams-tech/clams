#![doc = "Streams exact channel attribution and an explicit unattributed remainder alongside node profit and capital."]

mod allocate;

use super::calculation;
use crate::JournalReadError;
use bitcoin::{OutPoint, Txid};
use clams_ledger::{Amount, EntrySide};
use clams_reports::ReportStatus;
use clams_reports::lightning_profitability::ProfitEvent;
use clams_reports::lightning_profitability::ProfitProjector;
use clams_reports::lightning_yield::{Annualization, NodeYieldReport};
use clams_reports::time_weighted::{BalanceChange, BalanceEvent};
use clams_reports::time_weighted::{BalanceError, TimeWeightedProjector};
use clams_storage_sqlite::{JournalChannelFacts, LightningChannel, LndChannelState};
use std::collections::BTreeMap;

#[doc = "One channel's retained funding identity, state and exact operating result."]
#[non_exhaustive]
pub struct ChannelPnl {
    #[doc = "Native funding outpoint."]
    pub funding: OutPoint,
    #[doc = "Current native channel state."]
    pub state: LndChannelState,
    #[doc = "Known channel amounts, capital and yield with explicit coverage."]
    pub report: NodeYieldReport,
}

#[doc = "Channel attribution with an explicit remainder instead of invented fee allocations."]
#[non_exhaustive]
pub struct ChannelBreakdown {
    #[doc = "Incomplete when economic amounts cannot be assigned to a unique channel."]
    pub status: ReportStatus,
    #[doc = "One result per retained native channel."]
    pub rows: Vec<ChannelPnl>,
    #[doc = "Economic amounts without a unique channel attribution."]
    pub unattributed: NodeYieldReport,
}

pub(super) struct Channels {
    rows: BTreeMap<OutPoint, (LndChannelState, ProfitProjector, TimeWeightedProjector)>,
    aliases: BTreeMap<Vec<u8>, Option<OutPoint>>,
    transactions: BTreeMap<Txid, Option<OutPoint>>,
    unattributed: (ProfitProjector, TimeWeightedProjector),
    partial: bool,
    period: clams_reports::lightning_profitability::ProfitPeriod,
}
impl Channels {
    pub(super) fn new(
        catalogue: Vec<LightningChannel>,
        profit: ProfitProjector,
        capital: TimeWeightedProjector,
    ) -> Self {
        let mut rows = BTreeMap::new();
        let mut aliases = BTreeMap::new();
        let mut transactions = BTreeMap::new();
        for channel in catalogue {
            for alias in channel.aliases {
                insert(&mut aliases, alias, channel.funding);
            }
            for txid in channel.transactions {
                insert(&mut transactions, txid, channel.funding);
            }
            rows.insert(
                channel.funding,
                (channel.state, profit.clone(), capital.clone()),
            );
        }
        Self {
            rows,
            aliases,
            transactions,
            period: profit.period(),
            unattributed: (profit, capital),
            partial: false,
        }
    }
    fn alias(&self, alias: &[u8]) -> Option<OutPoint> {
        self.aliases.get(alias).copied().flatten()
    }
    pub(super) fn push(
        &mut self,
        profit: Option<&ProfitEvent>,
        capital: &BalanceEvent,
        facts: &JournalChannelFacts,
    ) -> Result<(), JournalReadError> {
        let transaction = facts
            .transaction
            .and_then(|txid| self.transactions.get(&txid).copied().flatten());
        let mut profits = profit
            .map(|event| allocate::profit(self, event, facts, transaction))
            .unwrap_or_default();
        let mut capitals = allocate::capital(self, capital, facts, transaction)?;
        self.partial |= (profit.is_some_and(|event| {
            event.timestamp >= self.period.start && event.timestamp < self.period.end
        }) && profits.contains_key(&None))
            || capitals.get(&None).is_some_and(|amount| *amount != 0);
        if self.partial {
            self.unattributed.0.mark_partial();
            self.unattributed.1.mark_partial();
        }
        let targets = profits
            .keys()
            .chain(capitals.keys())
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        for target in targets {
            let bucket = match target.and_then(|target| self.rows.get_mut(&target)) {
                Some(row) => (&mut row.1, &mut row.2),
                None => (&mut self.unattributed.0, &mut self.unattributed.1),
            };
            if let Some(event) = profit
                && let Some(components) = profits.remove(&target)
            {
                bucket
                    .0
                    .push(&ProfitEvent {
                        components,
                        timestamp: event.timestamp,
                    })
                    .map_err(calculation)?;
            }
            if let Some(amount) = capitals.remove(&target).filter(|amount| *amount != 0) {
                push_capital(bucket.1, &balance(capital, amount)?)?;
            }
        }
        Ok(())
    }
    pub(super) fn finish(mut self) -> Result<ChannelBreakdown, JournalReadError> {
        let end = BalanceEvent {
            timestamp: self.period.end,
            changes: Vec::new(),
        };
        for (_, _, capital) in self.rows.values_mut() {
            push_capital(capital, &end)?;
        }
        push_capital(&mut self.unattributed.1, &end)?;
        let rows = self
            .rows
            .into_iter()
            .map(|(funding, (state, profit, capital))| {
                Ok(ChannelPnl {
                    funding,
                    state,
                    report: NodeYieldReport::try_new(
                        profit,
                        capital,
                        Annualization::year_365_25_days(),
                    )
                    .map_err(calculation)?,
                })
            })
            .collect::<Result<Vec<_>, JournalReadError>>()?;
        let (profit, capital) = self.unattributed;
        let unattributed =
            NodeYieldReport::try_new(profit, capital, Annualization::year_365_25_days())
                .map_err(calculation)?;
        let status = if self.partial
            || rows
                .iter()
                .any(|row| row.report.status() == ReportStatus::Incomplete)
        {
            ReportStatus::Incomplete
        } else {
            unattributed.status()
        };
        Ok(ChannelBreakdown {
            status,
            rows,
            unattributed,
        })
    }
}
fn balance(event: &BalanceEvent, amount: i128) -> Result<BalanceEvent, JournalReadError> {
    let magnitude = u64::try_from(amount.unsigned_abs()).map_err(calculation)?;
    Ok(BalanceEvent {
        timestamp: event.timestamp,
        changes: vec![BalanceChange {
            side: if amount >= 0 {
                EntrySide::Debit
            } else {
                EntrySide::Credit
            },
            amount: Amount::from_msats(magnitude),
        }],
    })
}

fn insert<K: Ord>(map: &mut BTreeMap<K, Option<OutPoint>>, key: K, funding: OutPoint) {
    map.entry(key)
        .and_modify(|entry| {
            if *entry != Some(funding) {
                *entry = None;
            }
        })
        .or_insert(Some(funding));
}
fn push_capital(
    capital: &mut TimeWeightedProjector,
    event: &BalanceEvent,
) -> Result<(), JournalReadError> {
    match capital.push(event) {
        Ok(()) => Ok(()),
        Err(BalanceError::Negative) => {
            capital.mark_partial();
            Ok(())
        }
        Err(error) => Err(calculation(error)),
    }
}
