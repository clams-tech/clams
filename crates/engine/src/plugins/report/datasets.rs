#![doc = r" Computes optional report plugin datasets (`holdings`, `balance_sheet`, `journal_entries`, `lightning_pnl`) on demand from one committed read snapshot."]

use std::collections::BTreeMap;

use clams_chart::AccountKind;
use clams_ledger::balances::{BalanceBasis, BalanceStatus};
use clams_ledger::{ConnectionId, DateTime, ReportStatus, Utc};
use clams_plugin_host::{
    ReportBalanceSheet, ReportBalanceSheetRow, ReportConnection, ReportConnectionHolding,
    ReportHoldingLot, ReportHoldings, ReportJournalRow, ReportLightningPnl,
};
use clams_reports::AssetMetadata;
use clams_reports::account_balances::{
    AccountBalanceMetadata, AccountBalanceOptions, ConnectionBreakdown,
};
use clams_reports::holdings::HoldingsLimits;
use clams_reports::journal_entries::{ReportRange, ReportStreamLimits};
use clams_reports::lightning_profitability::OperatingResult;
use clams_reports::lightning_yield::{SignedYield, YieldOutcome};
use clams_storage_sqlite::api::journal::JournalReadLimits;
use clams_storage_sqlite::api::{ConnectionKind, PageLimit};

use super::{ReportExportError, ReportExportRequest, qty_msat};
use crate::balance_sheet::BalanceSheetRequest;
use crate::journal_entries::JournalEntriesRequest;
use crate::lightning_pnl::LightningPnlRequest;
use crate::lots::{HoldingsBreakdown, HoldingsRequest};
use crate::{CancellationToken, EngineRead};

const MAX_JOURNAL_MATERIALIZED_BYTES: u64 = 128 * 1024 * 1024;

fn year_end_cutoff(end: DateTime<Utc>) -> DateTime<Utc> {
    end.checked_sub_signed(chrono::TimeDelta::nanoseconds(1))
        .unwrap_or(end)
}

fn connection_labels(
    read: &EngineRead<'_>,
) -> Result<BTreeMap<ConnectionId, String>, ReportExportError> {
    let mut ids = Vec::new();
    let mut cursor = None;
    loop {
        let page = read.connections(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            ids.push(record.id);
        }
        let Some(next) = page.next else {
            break;
        };
        cursor = Some(next);
    }
    let mut labels = BTreeMap::new();
    for chunk in ids.chunks(100) {
        for record in read
            .connection_configurations_batch(chunk, PageLimit::default())?
            .into_iter()
            .flatten()
        {
            labels.insert(
                record.configuration.connection_id,
                record.configuration.label,
            );
        }
    }
    Ok(labels)
}

pub(super) fn holdings(
    read: &EngineRead<'_>,
    request: &ReportExportRequest,
) -> Result<Vec<ReportHoldings>, ReportExportError> {
    let as_of = year_end_cutoff(request.tax_year.end());
    let labels = connection_labels(read)?;
    let limits = HoldingsLimits::try_new(200_000, 10_000, 10_000, 10_000)
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let receipt = read
        .holdings(&HoldingsRequest {
            fiat: request.fiat.clone(),
            policy: request.policy.clone(),
            network: request.network.clone(),
            as_of,
            read_limits: JournalReadLimits::default(),
            limits,
            breakdown: HoldingsBreakdown::Connection,
        })
        .map_err(ReportExportError::Holdings)?;
    let report = &receipt.report;
    let totals = report.totals();
    let mut lots = Vec::with_capacity(report.rows().len());
    for row in report.rows() {
        let acquisition = row.lot().acquisition();
        let acquired_at = acquisition.recognized_at();
        let start = acquisition.holding_period_start();
        let id = acquisition.key().id().as_str().to_owned();
        lots.push(ReportHoldingLot {
            quantity_msat: qty_msat(row.lot().remaining_quantity(), &id)?,
            id,
            acquired_at,
            cost_basis: row.basis().clone(),
            market_value: row.value(),
            unrealized_gain: row.gain(),
            holding_period_start: (start != acquired_at).then_some(start),
            evidence: acquisition.evidence().as_str().to_owned(),
        });
    }
    let mut connections = Vec::with_capacity(receipt.connections.len());
    for custody in &receipt.connections {
        let id = custody.connection_id.to_string();
        let label = labels
            .get(&custody.connection_id)
            .cloned()
            .unwrap_or_else(|| id.clone());
        connections.push(ReportConnectionHolding {
            quantity_msat: qty_msat(custody.quantity, &id)?,
            connection: ReportConnection { id, label },
        });
    }
    Ok(vec![ReportHoldings {
        as_of,
        network: receipt.network.clone(),
        status: report.context().coverage.status(),
        total_quantity_msat: qty_msat(totals.quantity(), &receipt.network)?,
        known_basis: totals.known_basis(),
        unknown_basis_quantity_msat: qty_msat(totals.unknown_basis_quantity(), &receipt.network)?,
        market_value: totals.total_value(),
        unrealized_gain: totals.known_gain(),
        lots,
        connections,
    }])
}

const fn account_kind_str(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Asset => "asset",
        AccountKind::Liability => "liability",
        AccountKind::Equity => "equity",
        AccountKind::Income => "income",
        AccountKind::Expense => "expense",
    }
}

const fn balance_status(status: BalanceStatus) -> ReportStatus {
    match status {
        BalanceStatus::Complete => ReportStatus::Complete,
        BalanceStatus::Incomplete => ReportStatus::Incomplete,
        BalanceStatus::Unknown => ReportStatus::Unknown,
    }
}

fn combine_status(current: ReportStatus, next: ReportStatus) -> ReportStatus {
    match (current, next) {
        (ReportStatus::Complete, ReportStatus::Complete) => ReportStatus::Complete,
        (ReportStatus::Unknown, ReportStatus::Unknown) => ReportStatus::Unknown,
        _ => ReportStatus::Incomplete,
    }
}

pub(super) fn balance_sheet(
    read: &EngineRead<'_>,
    request: &ReportExportRequest,
) -> Result<ReportBalanceSheet, ReportExportError> {
    let as_of = year_end_cutoff(request.tax_year.end());
    let cancellation = CancellationToken::default();
    let prepared = read
        .prepare_balance_sheet(
            &BalanceSheetRequest {
                as_of,
                basis: BalanceBasis::Inception,
                account_options: AccountBalanceOptions {
                    connection_breakdown: ConnectionBreakdown::Omit,
                },
                postings: clams_reports::account_balances::PostingSelection::default(),
                read_limits: JournalReadLimits::default(),
            },
            &cancellation,
        )
        .map_err(ReportExportError::BalanceSheet)?;
    let generation_metadata = prepared
        .generation_report_metadata()
        .map_err(ReportExportError::BalanceSheet)?;
    let chart = crate::chart_edit::read_chart(read)?;
    let assets: Vec<AssetMetadata> = generation_metadata
        .assets
        .iter()
        .map(|asset| AssetMetadata::try_new(asset.id, &asset.code, &asset.unit, asset.precision))
        .collect::<Result<_, _>>()
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let metadata = AccountBalanceMetadata::try_new(assets, Vec::new())
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let receipt = prepared
        .calculate(&chart, &metadata, &cancellation)
        .map_err(ReportExportError::BalanceSheet)?;
    let mut overall = None;
    let mut rows = Vec::new();
    for section in &receipt.networks {
        let balances = section.report.account_balances();
        let section_status = balance_status(balances.status());
        overall = Some(overall.map_or(section_status, |prev| combine_status(prev, section_status)));
        for account in balances.accounts() {
            for asset in account.assets() {
                if let Some(direct) = asset.direct() {
                    let net = direct.observed_net();
                    rows.push(ReportBalanceSheetRow {
                        network: section.network.clone(),
                        account_key: account.account().key().as_str().to_owned(),
                        account_name: account.account().label().as_str().to_owned(),
                        category: account_kind_str(account.account().kind()).to_owned(),
                        asset: asset.asset().code().to_owned(),
                        unit: asset.asset().unit().to_owned(),
                        balance: net.amount().to_string(),
                        side: net
                            .side()
                            .map_or("zero", clams_ledger::EntrySide::as_str)
                            .to_owned(),
                    });
                }
            }
        }
    }
    Ok(ReportBalanceSheet {
        as_of,
        status: overall.unwrap_or(ReportStatus::Complete),
        rows,
    })
}

pub(super) fn journal_entries(
    read: &EngineRead<'_>,
    request: &ReportExportRequest,
) -> Result<Vec<ReportJournalRow>, ReportExportError> {
    let range = ReportRange::try_new(Some(request.tax_year.start()), Some(request.tax_year.end()))
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let limits = ReportStreamLimits::try_new(1_000_000, 4_000_000, 10_000)
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let receipt = read
        .journal_entries(
            &JournalEntriesRequest {
                range,
                limits,
                max_materialized_bytes: MAX_JOURNAL_MATERIALIZED_BYTES,
            },
            &CancellationToken::default(),
        )
        .map_err(ReportExportError::JournalEntries)?;
    Ok(receipt
        .report
        .rows()
        .iter()
        .map(|row| ReportJournalRow {
            journal_id: row.journal_id().as_str().to_owned(),
            event_id: row.event_id().map(str::to_owned),
            occurred_at: row.timestamp(),
            account_name: row.account_label().to_owned(),
            asset: row.asset_code().to_owned(),
            unit: row.unit().to_owned(),
            side: row.side().as_str().to_owned(),
            amount: row.amount().to_string(),
            role: row.role().as_str().to_owned(),
            connection: ReportConnection {
                id: row.connection_id().to_string(),
                label: row.connection_label().to_owned(),
            },
            network: row.network().map(str::to_owned),
            note: row.note().map(str::to_owned),
            tags: row.tags().to_vec(),
        })
        .collect())
}

fn net_msat(result: OperatingResult, context: &str) -> Result<i64, ReportExportError> {
    let (negative, amount) = match result {
        OperatingResult::Surplus(amount) => (false, amount),
        OperatingResult::Deficit(amount) => (true, amount),
    };
    let mag = qty_msat(amount, context)?;
    let signed = i64::try_from(mag).or(Err(ReportExportError::Quantity(context.to_owned())))?;
    if negative {
        signed
            .checked_neg()
            .ok_or_else(|| ReportExportError::Quantity(context.to_owned()))
    } else {
        Ok(signed)
    }
}

fn format_ratio(ratio: clams_ledger::ExactRatio, negative: bool) -> Option<String> {
    let scale = 1_000_000_u128;
    let scaled = ratio
        .numerator()
        .checked_mul(scale)?
        .checked_div(ratio.denominator())?;
    let whole = scaled.checked_div(scale)?;
    let frac = scaled.checked_rem(scale)?;
    if negative && scaled > 0 {
        Some(format!("-{whole}.{frac:06}"))
    } else {
        Some(format!("{whole}.{frac:06}"))
    }
}

fn format_yield(outcome: YieldOutcome) -> Option<String> {
    match outcome {
        YieldOutcome::Available(SignedYield::Nonnegative(ratio)) => format_ratio(ratio, false),
        YieldOutcome::Available(SignedYield::Negative(ratio)) => format_ratio(ratio, true),
        YieldOutcome::Unavailable(_) => None,
    }
}

fn average_capital_msat(
    capital: &clams_reports::time_weighted::TimeWeightedReport,
) -> Result<Option<u64>, ReportExportError> {
    let average = capital
        .observed_average()
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let Some(ratio) = average else {
        return Ok(None);
    };
    let Some(millisats) = ratio
        .numerator()
        .checked_mul(1_000)
        .and_then(|scaled| scaled.checked_div(ratio.denominator()))
    else {
        return Ok(None);
    };
    u64::try_from(millisats)
        .map(Some)
        .or(Err(ReportExportError::Quantity(
            "average_capital".to_owned(),
        )))
}

pub(super) fn lightning_pnl(
    read: &EngineRead<'_>,
    request: &ReportExportRequest,
) -> Result<Vec<ReportLightningPnl>, ReportExportError> {
    let cancellation = CancellationToken::default();
    let labels = connection_labels(read)?;
    let mut nodes = Vec::new();
    let mut cursor = None;
    loop {
        let page = read.connections(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            if !matches!(
                record.kind,
                ConnectionKind::CoreLn
                    | ConnectionKind::Lnd
                    | ConnectionKind::Phoenixd
                    | ConnectionKind::Nwc
            ) {
                continue;
            }
            let report = read
                .lightning_pnl(
                    LightningPnlRequest {
                        connection: record.id,
                        from: Some(request.tax_year.start()),
                        to: Some(request.tax_year.end()),
                        channels: false,
                    },
                    &cancellation,
                )
                .map_err(ReportExportError::LightningPnl)?;
            let id = record.id.to_string();
            let label = labels
                .get(&record.id)
                .cloned()
                .unwrap_or_else(|| id.clone());
            let totals = report.node.profit().totals();
            nodes.push(ReportLightningPnl {
                connection: ReportConnection {
                    id: id.clone(),
                    label,
                },
                status: report.node.status(),
                routing_income_msat: qty_msat(totals.routing_income, &id)?,
                liquidity_cost_msat: qty_msat(totals.liquidity_cost, &id)?,
                lifecycle_mining_cost_msat: qty_msat(totals.lifecycle_mining_cost, &id)?,
                net_profit_msat: net_msat(report.node.profit().known_subtotal(), &id)?,
                average_capital_msat: average_capital_msat(report.node.capital())?,
                annualized_yield: format_yield(report.node.outcome()),
            });
        }
        let Some(next) = page.next else {
            return Ok(nodes);
        };
        cursor = Some(next);
    }
}
