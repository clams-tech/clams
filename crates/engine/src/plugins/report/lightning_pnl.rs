#![doc = r" Builds the optional `lightning_pnl` dataset for report plugins."]

use clams_plugin_host::{ReportConnection, ReportLightningPnl};
use clams_reports::lightning_profitability::OperatingResult;
use clams_reports::lightning_yield::{SignedYield, YieldOutcome};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, PageLimit};

use super::datasets::connection_labels;
use super::gains_convert::qty_msat;
use super::{ReportExportError, ReportExportRequest};
use crate::lightning_pnl::LightningPnlRequest;
use crate::{CancellationToken, EngineRead};

fn net_msat(result: OperatingResult, context: &str) -> Result<i64, ReportExportError> {
    let (negative, amount) = match result {
        OperatingResult::Surplus(amount) => (false, amount),
        OperatingResult::Deficit(amount) => (true, amount),
        _ => return Err(ReportExportError::Quantity(context.to_owned())),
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
        YieldOutcome::Unavailable(_) | _ => None,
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
    cancellation: &CancellationToken,
) -> Result<Vec<ReportLightningPnl>, ReportExportError> {
    let labels = connection_labels(read)?;
    let mut nodes = Vec::new();
    let mut cursor = None;
    loop {
        if cancellation.is_cancelled() {
            return Err(ReportExportError::Cancelled);
        }
        let page = read.connections(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            if record.state != ConnectionState::Active
                || !matches!(
                    record.kind,
                    ConnectionKind::CoreLn
                        | ConnectionKind::Lnd
                        | ConnectionKind::Phoenixd
                        | ConnectionKind::Nwc
                )
            {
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
                    cancellation,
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
