#![doc = "Presents exact node operating profit, capital and yield without choosing accounting treatment."]

mod document;

use crate::{args::report::LightningPnlArgs, storage::CliResult};
use clams_engine::{CancellationToken, lightning_pnl::LightningPnlRequest};
use clams_ledger::{Decimal, ExactRatio};
use clams_reports::lightning_profitability::OperatingResult;
use clams_reports::lightning_yield::{
    NodeYieldReport, SignedYield, YieldOutcome, YieldUnavailable,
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
    let connection_label = crate::connection::selector::label(&read, connection)?;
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
            document::sections(&connection_label, &report, args.detail, args.btc_unit)?,
        );
    }
    if json_output || crate::presentation::plain() {
        let summary = summary(&report.node)?;
        let channels = report.channels.as_ref().map(channel_summary).transpose()?;
        let document = json!({"schema":"clams.lightning-pnl.v1", "connection_id":connection.to_string(), "from":report.from.to_rfc3339(), "to":report.to.to_rfc3339(), "unit":"sat", "node":summary, "channels":channels});
        return if json_output {
            Ok(crate::presentation::format_json(&document)?)
        } else {
            Ok(crate::presentation::plain_record(&document))
        };
    }
    super::document::text(
        TITLE,
        document::sections(&connection_label, &report, args.detail, args.btc_unit)?,
    )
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
        json_rows(report)?
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.map_or(Value::Null, Value::String)))
            .collect(),
    ))
}

fn json_rows(report: &NodeYieldReport) -> CliResult<Vec<(&'static str, Option<String>)>> {
    let profit = report.profit();
    let totals = profit.totals();
    let (annualized, unavailable) = yield_fields(report)?;
    let average = report
        .capital()
        .definitive_average()?
        .map(|value| rounded(value, 3).map(|value| value.normalize().to_string()))
        .transpose()?;
    Ok(vec![
        ("status", Some(report.status().as_str().to_owned())),
        ("routing_income", Some(totals.routing_income.to_string())),
        ("liquidity_fees", Some(totals.liquidity_cost.to_string())),
        (
            "onchain_fees",
            Some(totals.lifecycle_mining_cost.to_string()),
        ),
        (
            "ordinary_payment_fees",
            Some(totals.ordinary_payment_fee.to_string()),
        ),
        (
            "out_of_scope_fees",
            Some(totals.out_of_scope_cost.to_string()),
        ),
        (
            "unresolved_fees",
            Some(totals.unresolved_candidate.to_string()),
        ),
        (
            "unattributed_onchain_fee_candidates",
            Some(totals.unattributed_lifecycle_cost.to_string()),
        ),
        ("known_subtotal", Some(signed(profit.known_subtotal()))),
        ("net_result", profit.complete_net().map(signed)),
        ("average_capital", average),
        ("annualized_yield_percent", annualized),
        ("yield_unavailable", unavailable.map(str::to_owned)),
    ])
}

fn yield_fields(report: &NodeYieldReport) -> CliResult<(Option<String>, Option<&'static str>)> {
    Ok(match report.outcome() {
        YieldOutcome::Available(value) => (
            Some(signed_ratio_decimal(value.percentage()?)?.to_string()),
            None,
        ),
        YieldOutcome::Unavailable(reason) => (None, Some(unavailable_reason(reason))),
    })
}

fn unavailable_reason(reason: YieldUnavailable) -> &'static str {
    match reason {
        YieldUnavailable::ProfitIncomplete => "profit_incomplete",
        YieldUnavailable::CapitalIncomplete => "capital_incomplete",
        YieldUnavailable::ZeroDuration => "zero_duration",
        YieldUnavailable::ZeroCapital => "zero_capital",
    }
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

fn rounded(value: ExactRatio, precision: u8) -> CliResult<Decimal> {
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

fn signed_ratio_decimal(value: SignedYield) -> CliResult<Decimal> {
    let mut rounded = rounded(value.magnitude(), 8)?;
    if matches!(value, SignedYield::Negative(_)) && !rounded.is_zero() {
        rounded.set_sign_negative(true);
    }
    Ok(rounded.normalize())
}
