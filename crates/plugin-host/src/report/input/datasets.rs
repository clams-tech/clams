#![doc = r" Optional dataset inputs for report plugins (`holdings`, `balance_sheet`, `journal_entries`, `lightning_pnl`) and unused designations, plus their WIT lowering."]

use clams_ledger::{Amount, ReportStatus, Timestamp, Zone};
use clams_lots::Basis;
use clams_reports::holding_period::HoldingPeriods;
use clams_reports::holdings::HoldingGain;
use clams_reports::realized_gains::DisposalLeg;

use super::super::wit;
use super::ReportConnection;
use super::lower::{basis, status};

#[doc = r" A saved lot designation not applied to any disposal in a network."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportUnusedDesignation {
    #[doc = r" Disposal lot identity the designation names."]
    pub disposal_id: String,
    #[doc = r" Principal or fee leg."]
    pub leg: DisposalLeg,
    #[doc = r" Stable reason name why it was unused."]
    pub reason: String,
}

#[doc = r" One remaining open lot at year end."]
#[derive(Clone, Debug)]
pub struct ReportHoldingLot {
    #[doc = r" Lot identity."]
    pub id: String,
    #[doc = r" Acquisition timestamp."]
    pub acquired_at: Timestamp,
    #[doc = r" Remaining quantity in the snapshot's asset unit."]
    pub quantity: Amount,
    #[doc = r" Remaining cost basis."]
    pub cost_basis: Basis,
    #[doc = r" Allocated year-end market value, if a closing rate was cached."]
    pub market_value: Option<Amount>,
    #[doc = r" Unrealized gain or loss, when both basis and value are known."]
    pub unrealized_gain: Option<HoldingGain>,
    #[doc = r" Effective holding-period start when different from `acquired_at`."]
    pub holding_period_start: Option<Timestamp>,
    #[doc = r" Evidence reference of the acquisition."]
    pub evidence: String,
}

#[doc = r" Remaining custody held by one connection at year end."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportConnectionHolding {
    #[doc = r" The connection."]
    pub connection: ReportConnection,
    #[doc = r" Remaining quantity in the snapshot's asset unit."]
    pub quantity: Amount,
}

#[doc = r" Year-end holdings snapshot for one source network."]
#[derive(Clone, Debug)]
pub struct ReportHoldings {
    #[doc = r" Inclusive cutoff instant."]
    pub as_of: Timestamp,
    #[doc = r" Source network."]
    pub network: String,
    #[doc = r" Exact asset code for the snapshot's quantities, such as `BTC`."]
    pub asset: String,
    #[doc = r" Overall holdings status."]
    pub status: ReportStatus,
    #[doc = r" Total remaining quantity in the asset's accounting unit."]
    pub total_quantity: Amount,
    #[doc = r" Known remaining basis subtotal."]
    pub known_basis: Amount,
    #[doc = r" Remaining quantity with unknown basis in the asset's accounting unit."]
    pub unknown_basis_quantity: Amount,
    #[doc = r" Whole-pool market value at year end."]
    pub market_value: Option<Amount>,
    #[doc = r" Unrealized gain subtotal over known-basis lots."]
    pub unrealized_gain: Option<HoldingGain>,
    #[doc = r" Remaining open lots in FIFO order."]
    pub lots: Vec<ReportHoldingLot>,
    #[doc = r" Per-connection custody breakdown."]
    pub connections: Vec<ReportConnectionHolding>,
}

#[doc = r" One direct account/asset row of the year-end balance sheet."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportBalanceSheetRow {
    #[doc = r" Source network."]
    pub network: String,
    #[doc = r" Chart account semantic key."]
    pub account_key: String,
    #[doc = r" Account display name."]
    pub account_name: String,
    #[doc = r" Account category (`asset`, `liability`, `equity`, `income`, `expense`)."]
    pub category: String,
    #[doc = r" Asset code."]
    pub asset: String,
    #[doc = r" Asset display unit."]
    pub unit: String,
    #[doc = r" Observed net balance magnitude."]
    pub balance: String,
    #[doc = r" Side of the net balance (`debit` or `credit`)."]
    pub side: String,
}

#[doc = r" Year-end balance sheet across networks."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportBalanceSheet {
    #[doc = r" Inclusive cutoff instant."]
    pub as_of: Timestamp,
    #[doc = r" Overall balance-sheet status."]
    pub status: ReportStatus,
    #[doc = r" Non-empty direct account/asset rows."]
    pub rows: Vec<ReportBalanceSheetRow>,
}

#[doc = r" One journal posting row within the tax year."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportJournalRow {
    #[doc = r" Journal identity."]
    pub journal_id: String,
    #[doc = r" Source event identity, if retained."]
    pub event_id: Option<String>,
    #[doc = r" Journal timestamp."]
    pub occurred_at: Timestamp,
    #[doc = r" Account display name."]
    pub account_name: String,
    #[doc = r" Asset code."]
    pub asset: String,
    #[doc = r" Asset unit."]
    pub unit: String,
    #[doc = r" Posting side (`debit` or `credit`)."]
    pub side: String,
    #[doc = r" Exact posting amount."]
    pub amount: String,
    #[doc = r" Posting role."]
    pub role: String,
    #[doc = r" Posting connection."]
    pub connection: ReportConnection,
    #[doc = r" Source network, if retained."]
    pub network: Option<String>,
    #[doc = r" User note on the journal."]
    pub note: Option<String>,
    #[doc = r" User tags on the journal."]
    pub tags: Vec<String>,
}

#[doc = r" One Lightning node's operating P&L for the tax year."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportLightningPnl {
    #[doc = r" Lightning node connection."]
    pub connection: ReportConnection,
    #[doc = r" Combined profit and capital status."]
    pub status: ReportStatus,
    #[doc = r" External routing fee income in millisatoshis."]
    pub routing_income_msat: u64,
    #[doc = r" Attributed liquidity operating fees in millisatoshis."]
    pub liquidity_cost_msat: u64,
    #[doc = r" Attributed channel lifecycle mining fees in millisatoshis."]
    pub lifecycle_mining_cost_msat: u64,
    #[doc = r" Known net operating profit (negative for a deficit) in millisatoshis."]
    pub net_profit_msat: i64,
    #[doc = r" Observed time-weighted capital average in millisatoshis."]
    pub average_capital_msat: Option<u64>,
    #[doc = r" Annualized yield ratio as decimal text when complete."]
    pub annualized_yield: Option<String>,
}

fn date_text(at: Timestamp, zone: Zone) -> String {
    zone.local_date(at).to_string()
}

fn opt_amount(value: Option<Amount>) -> wit::Amount {
    match value {
        Some(amount) => wit::Amount::Known(amount.to_string()),
        None => wit::Amount::Unknown,
    }
}

fn holding_gain(value: Option<HoldingGain>) -> wit::Amount {
    match value {
        Some(HoldingGain::Gain(amount)) => wit::Amount::Known(amount.to_string()),
        Some(HoldingGain::Loss(amount)) => wit::Amount::Known(format!("-{amount}")),
        None | Some(_) => wit::Amount::Unknown,
    }
}

pub(super) fn lower_unused(item: &ReportUnusedDesignation) -> wit::datasets::UnusedDesignation {
    wit::datasets::UnusedDesignation {
        disposal_id: item.disposal_id.clone(),
        leg: match item.leg {
            DisposalLeg::Principal => wit::Leg::Principal,
            DisposalLeg::Fee | _ => wit::Leg::Fee,
        },
        reason: item.reason.clone(),
    }
}

pub(super) fn lower_holdings(
    snapshots: &[ReportHoldings],
    periods: Option<&HoldingPeriods>,
    zone: Zone,
) -> Vec<wit::datasets::HoldingsSnapshot> {
    snapshots
        .iter()
        .map(|snap| wit::datasets::HoldingsSnapshot {
            as_of: snap.as_of.timestamp(),
            as_of_date: date_text(snap.as_of, zone),
            network: snap.network.clone(),
            status: status(snap.status),
            asset: snap.asset.clone(),
            quantity_precision: snap.total_quantity.precision(),
            total_quantity: snap.total_quantity.to_string(),
            known_basis: snap.known_basis.to_string(),
            unknown_basis_quantity: snap.unknown_basis_quantity.to_string(),
            market_value: opt_amount(snap.market_value),
            unrealized_gain: holding_gain(snap.unrealized_gain),
            lots: snap
                .lots
                .iter()
                .map(|lot| wit::datasets::HoldingLot {
                    id: lot.id.clone(),
                    acquired_at: lot.acquired_at.timestamp(),
                    acquired_date: date_text(lot.acquired_at, zone),
                    quantity: lot.quantity.to_string(),
                    cost_basis: basis(&lot.cost_basis),
                    market_value: opt_amount(lot.market_value),
                    unrealized_gain: holding_gain(lot.unrealized_gain),
                    holding_period_start: lot.holding_period_start.map(Timestamp::timestamp),
                    holding_period_start_date: lot
                        .holding_period_start
                        .map(|at| date_text(at, zone)),
                    term: periods.map(|p| {
                        let start = lot.holding_period_start.unwrap_or(lot.acquired_at);
                        p.classify(start, snap.as_of, &zone).to_string()
                    }),
                    evidence: lot.evidence.clone(),
                })
                .collect(),
            connections: snap
                .connections
                .iter()
                .map(|item| wit::datasets::ConnectionHolding {
                    connection: wit::input::Connection {
                        id: item.connection.id.clone(),
                        label: item.connection.label.clone(),
                    },
                    quantity: item.quantity.to_string(),
                })
                .collect(),
        })
        .collect()
}

pub(super) fn lower_balance_sheet(
    sheet: &ReportBalanceSheet,
    zone: Zone,
) -> wit::datasets::BalanceSheetData {
    wit::datasets::BalanceSheetData {
        as_of: sheet.as_of.timestamp(),
        as_of_date: date_text(sheet.as_of, zone),
        status: status(sheet.status),
        rows: sheet
            .rows
            .iter()
            .map(|row| wit::datasets::BalanceSheetRow {
                network: row.network.clone(),
                account_key: row.account_key.clone(),
                account_name: row.account_name.clone(),
                category: row.category.clone(),
                asset: row.asset.clone(),
                unit: row.unit.clone(),
                balance: row.balance.clone(),
                side: row.side.clone(),
            })
            .collect(),
    }
}

pub(super) fn lower_journal_row(
    row: &ReportJournalRow,
    zone: Zone,
) -> wit::datasets::JournalEntryRow {
    wit::datasets::JournalEntryRow {
        journal_id: row.journal_id.clone(),
        event_id: row.event_id.clone(),
        occurred_at: row.occurred_at.timestamp(),
        occurred_date: date_text(row.occurred_at, zone),
        account_name: row.account_name.clone(),
        asset: row.asset.clone(),
        unit: row.unit.clone(),
        side: row.side.clone(),
        amount: row.amount.clone(),
        role: row.role.clone(),
        connection: wit::input::Connection {
            id: row.connection.id.clone(),
            label: row.connection.label.clone(),
        },
        network: row.network.clone(),
        note: row.note.clone(),
        tags: row.tags.clone(),
    }
}

pub(super) fn lower_lightning_pnl(
    nodes: &[ReportLightningPnl],
) -> Vec<wit::datasets::LightningNodePnl> {
    nodes
        .iter()
        .map(|node| wit::datasets::LightningNodePnl {
            connection: wit::input::Connection {
                id: node.connection.id.clone(),
                label: node.connection.label.clone(),
            },
            status: status(node.status),
            routing_income_msat: node.routing_income_msat,
            liquidity_cost_msat: node.liquidity_cost_msat,
            lifecycle_mining_cost_msat: node.lifecycle_mining_cost_msat,
            net_profit_msat: node.net_profit_msat,
            average_capital_msat: node.average_capital_msat,
            annualized_yield: node.annualized_yield.clone(),
        })
        .collect()
}
