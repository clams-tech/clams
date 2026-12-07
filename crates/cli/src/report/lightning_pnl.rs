#![doc = "Presents exact node operating profit, capital and yield without choosing accounting treatment."]

mod document;
mod fleet;

use crate::{
    args::report::LightningPnlArgs,
    report::lots::json::{amount_json, coverage_json, signed_json},
    storage::CliResult,
};
use clams_engine::{CancellationToken, api::LndChannelState, lightning_pnl::LightningPnlRequest};
use clams_ledger::{ConnectionId, ExactRatio};
use clams_reports::ReportStatus;
use clams_reports::lightning_profitability::OperatingResult;
use clams_reports::lightning_yield::{
    NodeYieldReport, SignedYield, YieldOutcome, YieldUnavailable, rounded, signed_ratio_decimal,
};
use serde_json::{Value, json};

#[doc = "The document title of the Lightning operating profit report."]
const TITLE: &str = "Lightning operating profit";

pub(super) fn run(
    args: &LightningPnlArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let from = super::journal_entries::parse_bound("--from", args.from.as_deref())?;
    let to = super::journal_entries::parse_bound("--to", args.to.as_deref())?;
    let engine = crate::book::open()?;
    let Some(selector) = args.connection.as_deref() else {
        return fleet::run(&engine, args, from, to, json_output, cancellation);
    };
    let connection = crate::connection::selector::resolve_connection(&engine, selector)?;
    let read = engine.read()?;
    let report = read.lightning_pnl(
        LightningPnlRequest::new(connection)
            .with_from(from)
            .with_to(to)
            .with_channels(args.channels),
        cancellation,
    )?;
    let connection_label = crate::connection::selector::label(&read, connection)?;
    let reasons = incomplete_reasons(&connection_label, &report.node);
    let next = next_command(&connection_label, &report.node);
    if let Some((path, paper)) =
        super::output_file::pdf_destination(&args.output, "report lightning-pnl")?
    {
        return super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.lightning-pnl-pdf.v1",
            json_output,
            TITLE,
            document::sections(
                &connection_label,
                &report,
                &reasons,
                next.as_deref(),
                args.detail,
                args.btc_unit,
            )?,
        );
    }
    if json_output || crate::presentation::plain() {
        let document = node_json(
            connection,
            &connection_label,
            &report,
            &reasons,
            next.as_deref(),
            true,
        )?;
        return if json_output {
            Ok(crate::presentation::format_json(&document)?)
        } else {
            Ok(crate::presentation::plain_record(&document))
        };
    }
    super::document::text(
        TITLE,
        document::sections(
            &connection_label,
            &report,
            &reasons,
            next.as_deref(),
            args.detail,
            args.btc_unit,
        )?,
    )
}

pub(super) fn node_json(
    connection: ConnectionId,
    connection_label: &str,
    report: &clams_engine::lightning_pnl::LightningPnlReport,
    reasons: &[String],
    next_command: Option<&str>,
    with_schema: bool,
) -> CliResult<Value> {
    let summary = summary(&report.node)?;
    let channels = report.channels.as_ref().map(channel_summary).transpose()?;
    let coverage = coverage_json(report.node.profit().coverage());
    let mut map = serde_json::Map::new();
    if with_schema {
        map.insert("schema".to_owned(), json!("clams.lightning-pnl.v1"));
    }
    map.insert("connection_id".to_owned(), json!(connection.to_string()));
    map.insert("connection_label".to_owned(), json!(connection_label));
    map.insert("unit".to_owned(), json!("sat"));
    map.insert(
        "range".to_owned(),
        json!({
            "from": report.from.to_rfc3339(),
            "to": report.to.to_rfc3339(),
            "endpoints_inclusive": false,
        }),
    );
    map.insert("coverage".to_owned(), coverage);
    map.insert("incomplete_reasons".to_owned(), json!(reasons));
    map.insert("next_command".to_owned(), json!(next_command));
    map.insert("node".to_owned(), summary);
    map.insert("channels".to_owned(), json!(channels));
    Ok(Value::Object(map))
}

pub(super) fn incomplete_reasons(connection_label: &str, report: &NodeYieldReport) -> Vec<String> {
    let quoted = format!("\"{}\"", connection_label.replace('"', "\\\""));
    let profit = report.profit();
    let mut reasons: Vec<String> = profit
        .coverage()
        .issues()
        .iter()
        .map(|issue| issue.detail().to_owned())
        .collect();
    let totals = profit.totals();
    if totals.unresolved_components > 0 {
        reasons.push(format!(
            "{} unresolved fee component(s) need fee policy classification (`clams config connection policy set {quoted}`)",
            totals.unresolved_components
        ));
    }
    if !totals.unattributed_lifecycle_cost.value().is_zero() {
        reasons.push(format!(
            "unattributed on-chain lifecycle fees ({} sat) were paid on another connection",
            totals.unattributed_lifecycle_cost
        ));
    }
    if report.status() == ReportStatus::Incomplete && reasons.is_empty() {
        reasons.push(format!(
            "supporting node coverage is incomplete; inspect with `clams connection get {quoted}`"
        ));
    }
    reasons
}

pub(super) fn next_command(connection_label: &str, report: &NodeYieldReport) -> Option<String> {
    if report.status() == ReportStatus::Complete {
        return None;
    }
    let quoted = format!("\"{}\"", connection_label.replace('"', "\\\""));
    let profit = report.profit();
    for issue in profit.coverage().issues() {
        if issue.detail().contains("journals issues list") {
            return Some(format!("clams journals issues list --connection {quoted}"));
        }
        if issue.detail().contains("connection sync") {
            return Some(format!("clams connection sync {quoted}"));
        }
    }
    if profit.totals().unresolved_components > 0 {
        return Some(format!("clams config connection policy set {quoted}"));
    }
    Some(format!("clams connection get {quoted}"))
}

fn channel_summary(channels: &clams_engine::lightning_pnl::ChannelBreakdown) -> CliResult<Value> {
    let rows = channels
        .rows
        .iter()
        .map(|row| {
            Ok(json!({
                "funding": row.funding.to_string(),
                "state": state(row.state),
                "result": summary(&row.report)?,
            }))
        })
        .collect::<CliResult<Vec<_>>>()?;
    Ok(
        json!({"status":channels.status.as_str(), "rows":rows, "unattributed":summary(&channels.unattributed)?}),
    )
}

fn summary(report: &NodeYieldReport) -> CliResult<Value> {
    let profit = report.profit();
    let totals = profit.totals();
    let (annualized, unavailable) = yield_fields(report)?;
    let average = report
        .capital()
        .definitive_average()?
        .map(exact_ratio_json)
        .transpose()?;
    Ok(json!({
        "status": report.status().as_str(),
        "routing_income": amount_json(totals.routing_income),
        "liquidity_fees": amount_json(totals.liquidity_cost),
        "onchain_fees": amount_json(totals.lifecycle_mining_cost),
        "ordinary_payment_fees": amount_json(totals.ordinary_payment_fee),
        "out_of_scope_fees": amount_json(totals.out_of_scope_cost),
        "unresolved_fees": amount_json(totals.unresolved_candidate),
        "unattributed_onchain_fee_candidates": amount_json(totals.unattributed_lifecycle_cost),
        "known_subtotal": operating_result_json(profit.known_subtotal()),
        "net_result": profit.complete_net().map(operating_result_json),
        "average_capital": average,
        "annualized_yield_percent": annualized,
        "yield_unavailable": unavailable,
    }))
}

fn exact_ratio_json(ratio: ExactRatio) -> CliResult<Value> {
    let decimal = rounded(ratio, 3)?;
    Ok(json!({
        "numerator": ratio.numerator().to_string(),
        "denominator": ratio.denominator().to_string(),
        "decimal": decimal.to_string(),
    }))
}

fn yield_fields(report: &NodeYieldReport) -> CliResult<(Option<Value>, Option<&'static str>)> {
    Ok(match report.outcome() {
        YieldOutcome::Available(value) => {
            let percent = value.percentage()?;
            let sign = match percent {
                SignedYield::Nonnegative(_) => "nonnegative",
                SignedYield::Negative(_) => "negative",
                _ => "unknown",
            };
            let decimal = signed_ratio_decimal(percent)?;
            (
                Some(json!({
                    "sign": sign,
                    "numerator": percent.magnitude().numerator().to_string(),
                    "denominator": percent.magnitude().denominator().to_string(),
                    "decimal": decimal.to_string(),
                })),
                None,
            )
        }
        YieldOutcome::Unavailable(reason) => (None, Some(unavailable_reason(reason))),
        _ => (None, Some("unknown")),
    })
}

fn unavailable_reason(reason: YieldUnavailable) -> &'static str {
    match reason {
        YieldUnavailable::ProfitIncomplete => "profit_incomplete",
        YieldUnavailable::CapitalIncomplete => "capital_incomplete",
        YieldUnavailable::ZeroDuration => "zero_duration",
        YieldUnavailable::ZeroCapital => "zero_capital",
        _ => "unknown",
    }
}

fn state(state: LndChannelState) -> &'static str {
    match state {
        LndChannelState::Open => "open",
        LndChannelState::Closed => "closed",
    }
}

fn operating_result_json(value: OperatingResult) -> Value {
    match value {
        OperatingResult::Surplus(amount) => signed_json("surplus", amount),
        OperatingResult::Deficit(amount) => signed_json("deficit", amount),
        _ => Value::Null,
    }
}
