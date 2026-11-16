#![doc = "Presents exact node operating profit, capital and yield without choosing accounting treatment."]

use crate::{args::report::LightningPnlArgs, storage::CliResult};
use clams_engine::{
    CancellationToken, LocalEngine, LocalEngineFactory, lightning_pnl::LightningPnlRequest,
};
use clams_ledger::ExactRatio;
use clams_reports::document::{Block, Section};
use clams_reports::lightning_profitability::OperatingResult;
use clams_reports::lightning_yield::{
    NodeYieldReport, SignedYield, YieldOutcome, YieldUnavailable,
};
use serde_json::{Value, json};

use super::document::{fields, section, table};

pub(super) fn run(
    args: &LightningPnlArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let from = super::journal_entries::parse_bound("--from", args.from.as_deref())?;
    let to = super::journal_entries::parse_bound("--to", args.to.as_deref())?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let connection = crate::connection::selector::resolve_connection(&engine, &args.connection)?;
    let read = engine.read()?;
    let report = read.lightning_pnl(
        LightningPnlRequest {
            connection,
            from,
            to,
            channels: args.channels,
        },
        cancellation,
    )?;
    if let Some(destination) = super::output_file::destination(&args.output)? {
        let super::output_file::Destination::Pdf { path, paper } = destination else {
            return Err("report lightning-pnl has no CSV output; add --format pdf".into());
        };
        return super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.lightning-pnl-pdf.v1",
            json_output,
            "Lightning operating profit",
            pdf_sections(&connection.to_string(), &report)?,
        );
    }
    if json_output || crate::presentation::plain() {
        let summary = summary(&report.node)?;
        let channels = report.channels.as_ref().map(channel_summary).transpose()?;
        let document = json!({"schema":"clams.lightning-pnl.v1", "connection_id":connection.to_string(), "from":report.from.to_rfc3339(), "to":report.to.to_rfc3339(), "unit":"sats", "node":summary, "channels":channels});
        return if json_output {
            Ok(crate::presentation::format_json(&document)?)
        } else {
            Ok(crate::presentation::plain_record(&document))
        };
    }
    let mut output = format!(
        "Period: {} to {} (exclusive)\n{}",
        report.from.to_rfc3339(),
        report.to.to_rfc3339(),
        human(&report.node)?
    );
    if let Some(channels) = report.channels {
        use std::fmt::Write as _;
        writeln!(&mut output, "\nChannels ({})", channels.status.as_str())?;
        for row in channels.rows {
            writeln!(&mut output, "\n{} ({})", row.funding, state(row.state))?;
            output.push_str(&human(&row.report)?);
        }
        output.push_str("\nUnattributed\n");
        output.push_str(&human(&channels.unattributed)?);
    }
    Ok(output)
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
    Ok(Value::Object(
        rows(report)?
            .into_iter()
            .map(|(key, _, value)| (key.to_owned(), value.map_or(Value::Null, Value::String)))
            .collect(),
    ))
}
fn human(report: &NodeYieldReport) -> CliResult<String> {
    Ok(crate::table::render(&VALUE_HEADINGS, &value_rows(report)?))
}

const VALUE_HEADINGS: [&str; 2] = ["Node performance (sats)", "Value"];

fn value_rows(report: &NodeYieldReport) -> CliResult<Vec<Vec<String>>> {
    Ok(rows(report)?
        .into_iter()
        .map(|(key, label, value)| {
            vec![
                label.to_owned(),
                value.unwrap_or_else(|| {
                    if key == "yield_unavailable" {
                        "none".into()
                    } else {
                        "unknown".into()
                    }
                }),
            ]
        })
        .collect())
}
fn rows(report: &NodeYieldReport) -> CliResult<Vec<(&'static str, &'static str, Option<String>)>> {
    let profit = report.profit();
    let totals = profit.totals();
    let (annualized, unavailable) = yield_fields(report)?;
    let average = report
        .capital()
        .definitive_average()?
        .map(|value| rounded(value, 3).map(|value| value.normalize().to_string()))
        .transpose()?;
    Ok(vec![
        (
            "status",
            "Status",
            Some(report.status().as_str().to_owned()),
        ),
        (
            "routing_income",
            "Routing income",
            Some(totals.routing_income.to_string()),
        ),
        (
            "liquidity_fees",
            "Liquidity fees",
            Some(totals.liquidity_cost.to_string()),
        ),
        (
            "onchain_fees",
            "On-chain fees",
            Some(totals.lifecycle_mining_cost.to_string()),
        ),
        (
            "ordinary_payment_fees",
            "Ordinary payment fees",
            Some(totals.ordinary_payment_fee.to_string()),
        ),
        (
            "out_of_scope_fees",
            "Out-of-scope fees",
            Some(totals.out_of_scope_cost.to_string()),
        ),
        (
            "unresolved_fees",
            "Unresolved fees",
            Some(totals.unresolved_candidate.to_string()),
        ),
        (
            "unattributed_onchain_fee_candidates",
            "Unattributed on-chain fees",
            Some(totals.unattributed_lifecycle_cost.to_string()),
        ),
        (
            "known_subtotal",
            "Known subtotal",
            Some(signed(profit.known_subtotal())),
        ),
        (
            "net_result",
            "Net result",
            profit.complete_net().map(signed),
        ),
        ("average_capital", "Average capital", average),
        ("annualized_yield_percent", "Annualized yield %", annualized),
        (
            "yield_unavailable",
            "Yield unavailable",
            unavailable.map(str::to_owned),
        ),
    ])
}

fn yield_fields(report: &NodeYieldReport) -> CliResult<(Option<String>, Option<&'static str>)> {
    Ok(match report.outcome() {
        YieldOutcome::Available(value) => (Some(signed_ratio(value.percentage()?)?), None),
        YieldOutcome::Unavailable(reason) => (
            None,
            Some(match reason {
                YieldUnavailable::ProfitIncomplete => "profit_incomplete",
                YieldUnavailable::CapitalIncomplete => "capital_incomplete",
                YieldUnavailable::ZeroDuration => "zero_duration",
                YieldUnavailable::ZeroCapital => "zero_capital",
            }),
        ),
    })
}

fn state(state: clams_storage_sqlite::LndChannelState) -> &'static str {
    match state {
        clams_storage_sqlite::LndChannelState::Open => "open",
        clams_storage_sqlite::LndChannelState::Closed => "closed",
    }
}

fn signed(value: OperatingResult) -> String {
    match value {
        OperatingResult::Surplus(amount) => amount.to_string(),
        OperatingResult::Deficit(amount) => format!("-{amount}"),
    }
}

fn rounded(value: ExactRatio, precision: u8) -> CliResult<clams_ledger::Decimal> {
    use clams_ledger::Decimal;
    let scaled = value.checked_mul(ExactRatio::new(10_u128.pow(u32::from(precision)), 1)?)?;
    let integer = scaled
        .numerator()
        .checked_div(scaled.denominator())
        .ok_or(clams_ledger::RatioError::Overflow)?;
    let remainder = scaled
        .numerator()
        .checked_rem(scaled.denominator())
        .ok_or(clams_ledger::RatioError::Overflow)?;
    let complement = scaled
        .denominator()
        .checked_sub(remainder)
        .ok_or(clams_ledger::RatioError::Overflow)?;
    let round_up = remainder > complement || (remainder == complement && integer % 2 != 0);
    let rounded = integer
        .checked_add(u128::from(round_up))
        .ok_or(clams_ledger::RatioError::Overflow)?;
    Ok(Decimal::try_from_i128_with_scale(
        i128::try_from(rounded)?,
        u32::from(precision),
    )?)
}
fn signed_ratio(value: SignedYield) -> CliResult<String> {
    let mut rounded = rounded(value.magnitude(), 8)?;
    if matches!(value, SignedYield::Negative(_)) && !rounded.is_zero() {
        rounded.set_sign_negative(true);
    }
    Ok(rounded.normalize().to_string())
}

fn pdf_sections(
    connection: &str,
    report: &clams_engine::lightning_pnl::LightningPnlReport,
) -> CliResult<Vec<Section>> {
    let mut node = vec![
        fields([
            ("Connection", connection.to_owned()),
            ("From (inclusive)", report.from.to_rfc3339()),
            ("To (exclusive)", report.to.to_rfc3339()),
        ]),
        table(&VALUE_HEADINGS, value_rows(&report.node)?),
    ];
    let Some(channels) = &report.channels else {
        return Ok(vec![section("Node", node)]);
    };
    node.push(Block::Paragraph(format!(
        "Channel attribution status: {}",
        channels.status.as_str()
    )));
    let mut blocks = Vec::new();
    for row in &channels.rows {
        blocks.push(Block::Heading(format!(
            "{} ({})",
            row.funding,
            state(row.state)
        )));
        blocks.push(table(&VALUE_HEADINGS, value_rows(&row.report)?));
    }
    blocks.push(Block::Heading("Unattributed".to_owned()));
    blocks.push(table(&VALUE_HEADINGS, value_rows(&channels.unattributed)?));
    Ok(vec![section("Node", node), section("Channels", blocks)])
}
