#![doc = "Aggregates Lightning operating profit and capital across all registered Lightning connections."]

mod render;

use clams_engine::api::{ConnectionKind, ConnectionState, MAX_PAGE_ROWS, StorageError};
use clams_engine::lightning_pnl::{LightningPnlReport, LightningPnlRequest};
use clams_engine::{CancellationToken, Engine, EngineRead, JournalReadError};
use clams_ledger::{Amount, ConnectionId, ExactRatio, Timestamp};
use clams_reports::ReportStatus;
use clams_reports::lightning_profitability::OperatingResult;
use serde_json::{Value, json};

use super::{
    TITLE, exact_ratio_json, incomplete_reasons, next_command, node_json, operating_result_json,
};
use crate::args::report::LightningPnlArgs;
use crate::report::lots::json::amount_json;
use crate::storage::CliResult;
use render::fleet_sections;

pub(super) struct NodeEntry {
    pub(super) id: ConnectionId,
    pub(super) label: String,
    pub(super) report: LightningPnlReport,
    pub(super) reasons: Vec<String>,
    pub(super) next_command: Option<String>,
}

pub(super) struct FleetTotals {
    pub(super) status: ReportStatus,
    pub(super) routing_income: Amount,
    pub(super) liquidity_fees: Amount,
    pub(super) onchain_fees: Amount,
    pub(super) ordinary_payment_fees: Amount,
    pub(super) out_of_scope_fees: Amount,
    pub(super) unresolved_fees: Amount,
    pub(super) unattributed_onchain_fee_candidates: Amount,
    pub(super) known_subtotal: OperatingResult,
    pub(super) net_result: Option<OperatingResult>,
    pub(super) average_capital: Option<ExactRatio>,
}

pub(super) fn run(
    engine: &Engine,
    args: &LightningPnlArgs,
    from: Option<Timestamp>,
    to: Option<Timestamp>,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let read = engine.read()?;
    let connections = lightning_connections(&read)?;
    if connections.is_empty() {
        return Err(
            "no Lightning connections found; register a Core Lightning, LND, NWC or Phoenixd connection first"
                .into(),
        );
    }
    let mut entries = Vec::new();
    let mut skipped_empty = 0_usize;
    for (id, label) in connections {
        let request = LightningPnlRequest::new(id)
            .with_from(from)
            .with_to(to)
            .with_channels(args.channels);
        match read.lightning_pnl(request, cancellation) {
            Ok(report) => {
                let reasons = incomplete_reasons(&label, &report.node);
                let next = next_command(&label, &report.node);
                entries.push(NodeEntry {
                    id,
                    label,
                    report,
                    reasons,
                    next_command: next,
                });
            }
            Err(JournalReadError::Storage(StorageError::InvalidInput(msg)))
                if msg.contains("has no journals to bound the period") =>
            {
                skipped_empty = skipped_empty.saturating_add(1);
            }
            Err(error) => return Err(error.into()),
        }
    }
    if entries.is_empty() {
        return Err(format!(
            "none of the {skipped_empty} Lightning connection(s) have journals to bound the period; specify --from and --to explicitly"
        )
        .into());
    }
    let totals = aggregate(&entries)?;
    let all_reasons: Vec<String> = entries
        .iter()
        .flat_map(|entry| {
            entry
                .reasons
                .iter()
                .map(|reason| format!("{}: {reason}", entry.label))
        })
        .collect();
    let fleet_next = entries.iter().find_map(|entry| entry.next_command.clone());
    if let Some((path, paper)) =
        crate::report::output_file::pdf_destination(&args.output, "report lightning-pnl")?
    {
        return crate::report::output_file::pdf(
            &read,
            path,
            paper,
            "clams.lightning-pnl-pdf.v1",
            json_output,
            TITLE,
            fleet_sections(&entries, &totals, &all_reasons, fleet_next.as_deref(), args)?,
        );
    }
    if json_output || crate::presentation::plain() {
        let nodes = entries
            .iter()
            .map(|entry| {
                node_json(
                    entry.id,
                    &entry.label,
                    &entry.report,
                    &entry.reasons,
                    entry.next_command.as_deref(),
                    false,
                )
            })
            .collect::<CliResult<Vec<_>>>()?;
        let document = json!({
            "schema": "clams.lightning-pnl-all.v1",
            "unit": "sat",
            "status": totals.status.as_str(),
            "node_count": entries.len(),
            "totals": totals_json(&totals)?,
            "incomplete_reasons": all_reasons,
            "next_command": fleet_next,
            "nodes": nodes,
        });
        return if json_output {
            Ok(crate::presentation::format_json(&document)?)
        } else {
            Ok(crate::presentation::plain_record(&document))
        };
    }
    crate::report::document::text(
        TITLE,
        fleet_sections(&entries, &totals, &all_reasons, fleet_next.as_deref(), args)?,
    )
}

fn lightning_connections(read: &EngineRead<'_>) -> CliResult<Vec<(ConnectionId, String)>> {
    let mut cursor = None;
    let mut out = Vec::new();
    let limit = crate::storage::page_limit(MAX_PAGE_ROWS)?;
    loop {
        let page = read.connections(cursor.as_ref(), limit)?;
        for record in page.items {
            if record.state != ConnectionState::Active {
                continue;
            }
            if matches!(
                record.kind,
                ConnectionKind::CoreLn
                    | ConnectionKind::Lnd
                    | ConnectionKind::Nwc
                    | ConnectionKind::Phoenixd
            ) {
                let label = crate::connection::selector::label(read, record.id)?;
                out.push((record.id, label));
            }
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    Ok(out)
}

fn aggregate(entries: &[NodeEntry]) -> CliResult<FleetTotals> {
    let mut routing_income = Amount::from_msats(0);
    let mut liquidity_fees = Amount::from_msats(0);
    let mut onchain_fees = Amount::from_msats(0);
    let mut ordinary_payment_fees = Amount::from_msats(0);
    let mut out_of_scope_fees = Amount::from_msats(0);
    let mut unresolved_fees = Amount::from_msats(0);
    let mut unattributed = Amount::from_msats(0);
    let mut subtotal_msats: i128 = 0;
    let mut all_complete = true;
    let mut total_capital: Option<ExactRatio> = Some(ExactRatio::new(0, 1)?);
    for entry in entries {
        let profit = entry.report.node.profit();
        let totals = profit.totals();
        routing_income = routing_income.checked_add(totals.routing_income)?;
        liquidity_fees = liquidity_fees.checked_add(totals.liquidity_cost)?;
        onchain_fees = onchain_fees.checked_add(totals.lifecycle_mining_cost)?;
        ordinary_payment_fees = ordinary_payment_fees.checked_add(totals.ordinary_payment_fee)?;
        out_of_scope_fees = out_of_scope_fees.checked_add(totals.out_of_scope_cost)?;
        unresolved_fees = unresolved_fees.checked_add(totals.unresolved_candidate)?;
        unattributed = unattributed.checked_add(totals.unattributed_lifecycle_cost)?;
        subtotal_msats = subtotal_msats
            .checked_add(operating_msats(profit.known_subtotal()))
            .ok_or("fleet operating subtotal overflow")?;
        if entry.report.node.status() != ReportStatus::Complete {
            all_complete = false;
        }
        match (
            total_capital,
            entry.report.node.capital().definitive_average()?,
        ) {
            (Some(acc), Some(cap)) => total_capital = Some(add_ratio(acc, cap)?),
            _ => total_capital = None,
        }
    }
    let known_subtotal = msats_to_operating(subtotal_msats)?;
    let net_result = all_complete.then_some(known_subtotal);
    let status = if all_complete {
        ReportStatus::Complete
    } else {
        ReportStatus::Incomplete
    };
    Ok(FleetTotals {
        status,
        routing_income,
        liquidity_fees,
        onchain_fees,
        ordinary_payment_fees,
        out_of_scope_fees,
        unresolved_fees,
        unattributed_onchain_fee_candidates: unattributed,
        known_subtotal,
        net_result,
        average_capital: total_capital,
    })
}

fn operating_msats(value: OperatingResult) -> i128 {
    match value {
        OperatingResult::Surplus(amount) => amount.value().mantissa(),
        OperatingResult::Deficit(amount) => amount.value().mantissa().saturating_neg(),
        _ => 0,
    }
}

fn msats_to_operating(msats: i128) -> CliResult<OperatingResult> {
    let magnitude = u64::try_from(msats.unsigned_abs())?;
    let amount = Amount::from_msats(magnitude);
    Ok(if msats >= 0 {
        OperatingResult::Surplus(amount)
    } else {
        OperatingResult::Deficit(amount)
    })
}

fn totals_json(totals: &FleetTotals) -> CliResult<Value> {
    let average = totals.average_capital.map(exact_ratio_json).transpose()?;
    Ok(json!({
        "status": totals.status.as_str(),
        "routing_income": amount_json(totals.routing_income),
        "liquidity_fees": amount_json(totals.liquidity_fees),
        "onchain_fees": amount_json(totals.onchain_fees),
        "ordinary_payment_fees": amount_json(totals.ordinary_payment_fees),
        "out_of_scope_fees": amount_json(totals.out_of_scope_fees),
        "unresolved_fees": amount_json(totals.unresolved_fees),
        "unattributed_onchain_fee_candidates": amount_json(totals.unattributed_onchain_fee_candidates),
        "known_subtotal": operating_result_json(totals.known_subtotal),
        "net_result": totals.net_result.map(operating_result_json),
        "average_capital": average,
    }))
}

fn add_ratio(left: ExactRatio, right: ExactRatio) -> CliResult<ExactRatio> {
    let common = gcd(left.denominator(), right.denominator());
    let right_scale = right
        .denominator()
        .checked_div(common)
        .ok_or("ratio denominator division error")?;
    let left_scale = left
        .denominator()
        .checked_div(common)
        .ok_or("ratio denominator division error")?;
    let numerator = left
        .numerator()
        .checked_mul(right_scale)
        .and_then(|lhs| {
            right
                .numerator()
                .checked_mul(left_scale)
                .and_then(|rhs| lhs.checked_add(rhs))
        })
        .ok_or("fleet average capital numerator overflow")?;
    let denominator = left
        .denominator()
        .checked_mul(right_scale)
        .ok_or("fleet average capital denominator overflow")?;
    Ok(ExactRatio::new(numerator, denominator)?)
}

const fn gcd(mut a: u128, mut b: u128) -> u128 {
    while let Some(rem) = a.checked_rem(b) {
        a = b;
        b = rem;
    }
    a
}
