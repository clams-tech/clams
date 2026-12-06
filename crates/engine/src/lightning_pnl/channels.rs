#![doc = "Streams exact channel attribution and an explicit unattributed remainder alongside node profit and capital."]

mod allocate;

use super::calculation;
use crate::JournalReadError;
use bitcoin::{OutPoint, Txid, hashes::Hash as _};
use clams_chart::{AssetAccount, ChartOfAccounts, StandardAccount};
use clams_journal::lightning_policy::CapitalUse;
use clams_ledger::{Amount, EntrySide, Instrument, InstrumentKind, JournalGroup};
use clams_reports::ReportStatus;
use clams_reports::lightning_profitability::{ProfitEvent, ProfitProjector, ProfitScope};
use clams_reports::lightning_yield::{Annualization, NodeYieldReport};
use clams_reports::time_weighted::{BalanceChange, BalanceEvent};
use clams_reports::time_weighted::{BalanceError, TimeWeightedProjector};
use clams_storage_sqlite::{JournalChannelFacts, LightningChannel, LndChannelState};
use std::collections::{BTreeMap, BTreeSet};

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
    template_profit: ProfitProjector,
    template_capital: TimeWeightedProjector,
    aliases: BTreeMap<Vec<u8>, Option<OutPoint>>,
    transactions: BTreeMap<Txid, Option<OutPoint>>,
    unattributed: (ProfitProjector, TimeWeightedProjector),
    partial: bool,
    period: clams_reports::lightning_profitability::ProfitPeriod,
}
pub(super) struct ChannelPushInput<'a> {
    pub(super) event_kind: &'a str,
    pub(super) journal: &'a JournalGroup,
    pub(super) scope: ProfitScope,
    pub(super) chart: &'a ChartOfAccounts,
    pub(super) capital_choice: Option<CapitalUse>,
    pub(super) profit: Option<&'a ProfitEvent>,
    pub(super) capital: &'a BalanceEvent,
    pub(super) facts: &'a JournalChannelFacts,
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
            template_profit: profit.clone(),
            template_capital: capital.clone(),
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
    fn register_channel_instrument(&mut self, outpoint: OutPoint, closed: bool) {
        let state = if closed {
            LndChannelState::Closed
        } else {
            LndChannelState::Open
        };
        insert(&mut self.transactions, outpoint.txid, outpoint);
        self.rows
            .entry(outpoint)
            .and_modify(|row| {
                if closed {
                    row.0 = LndChannelState::Closed;
                }
            })
            .or_insert_with(|| {
                (
                    state,
                    self.template_profit.clone(),
                    self.template_capital.clone(),
                )
            });
    }
    pub(super) fn push(&mut self, input: &ChannelPushInput<'_>) -> Result<(), JournalReadError> {
        let closed = input.event_kind == "channel.close";
        let (journal_channel, direct_capitals) = self.extract_channel_instruments(
            input.journal,
            input.scope,
            input.chart,
            input.capital_choice,
            closed,
        )?;
        let transaction = journal_channel.or_else(|| {
            input
                .facts
                .transaction
                .and_then(|txid| self.transactions.get(&txid).copied().flatten())
        });
        let mut profits = input
            .profit
            .map(|event| allocate::profit(self, event, input.facts, transaction))
            .unwrap_or_default();
        let mut capitals = allocate::capital(
            self,
            input.capital,
            input.facts,
            transaction,
            &direct_capitals,
        )?;
        self.partial |= (input.profit.is_some_and(|event| {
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
            if let Some(event) = input.profit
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
                push_capital(bucket.1, &balance(input.capital, amount)?)?;
            }
        }
        Ok(())
    }

    fn extract_channel_instruments(
        &mut self,
        journal: &JournalGroup,
        scope: ProfitScope,
        chart: &ChartOfAccounts,
        capital_choice: Option<CapitalUse>,
        closed: bool,
    ) -> Result<(Option<OutPoint>, BTreeMap<OutPoint, i128>), JournalReadError> {
        let mut touched = BTreeSet::new();
        let mut direct_capitals: BTreeMap<OutPoint, i128> = BTreeMap::new();
        for posting in journal.postings() {
            if posting.connection_id() != scope.node || posting.asset_id() != scope.bitcoin_asset {
                continue;
            }
            let Some(outpoint) = channel_outpoint(posting.instrument()) else {
                continue;
            };
            self.register_channel_instrument(outpoint, closed);
            touched.insert(outpoint);
            if capital_choice != Some(CapitalUse::OutsideOperatingCapital)
                && is_operating_capital_account(chart, posting.account_id())
            {
                let signed = signed_msats(posting.side(), posting.amount())?;
                let slot = direct_capitals.entry(outpoint).or_default();
                *slot = slot
                    .checked_add(signed)
                    .ok_or_else(|| calculation(BalanceError::Overflow))?;
            }
        }
        let unique = (touched.len() == 1)
            .then(|| touched.into_iter().next())
            .flatten();
        Ok((unique, direct_capitals))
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

fn channel_outpoint(instrument: Instrument) -> Option<OutPoint> {
    if instrument.kind() != InstrumentKind::Channel {
        return None;
    }
    let key = instrument.provider_key();
    let (txid_bytes, rest) = key.split_first_chunk::<32>()?;
    let (vout_bytes, trailing) = rest.split_first_chunk::<4>()?;
    if !trailing.is_empty() {
        return None;
    }
    Some(OutPoint::new(
        Txid::from_byte_array(*txid_bytes),
        u32::from_be_bytes(*vout_bytes),
    ))
}

fn is_operating_capital_account(
    chart: &ChartOfAccounts,
    account_id: clams_ledger::AccountId,
) -> bool {
    chart.path(account_id).is_some_and(|path| {
        path.iter().any(|account| {
            account.id() == StandardAccount::Asset(AssetAccount::Lightning).id()
                || account.id() == StandardAccount::Asset(AssetAccount::ChannelClaims).id()
        })
    })
}

fn signed_msats(side: EntrySide, amount: Amount) -> Result<i128, JournalReadError> {
    let magnitude = amount.value().mantissa();
    if side == EntrySide::Debit {
        Ok(magnitude)
    } else {
        magnitude
            .checked_neg()
            .ok_or_else(|| calculation(BalanceError::Overflow))
    }
}
