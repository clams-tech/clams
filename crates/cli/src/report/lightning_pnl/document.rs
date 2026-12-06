#![doc = "Human and PDF sections for Lightning operating profit, capital and channel comparison."]

use clams_engine::lightning_pnl::{ChannelBreakdown, LightningPnlReport};
use clams_ledger::ExactRatio;
use clams_reports::document::{Block, MAX_SECTION_BLOCKS, Section};
use clams_reports::lightning_profitability::OperatingResult;
use clams_reports::lightning_yield::{
    NodeYieldReport, YieldOutcome, rounded, signed_ratio_decimal,
};

use super::{state, unavailable_reason};
use crate::args::report::BtcDisplayUnit;
use crate::display::{btc_unit_label, decimal, has_sub_satoshi, sat_amount, sat_negative};
use crate::report::document::{fields, push_fractional_sat_note, section, table};
use crate::storage::CliResult;

#[doc = "Satoshis per whole Bitcoin used to convert average capital ratios for BTC display."]
const SATS_PER_BTC: u128 = 100_000_000;

#[doc = "Millisatoshis per satoshi used to convert average capital ratios for msat display."]
const MSATS_PER_SAT: u128 = 1_000;

#[doc = "Builds human and PDF sections for a Lightning operating profit report."]
pub(super) fn sections(
    connection: &str,
    report: &LightningPnlReport,
    reasons: &[String],
    next_command: Option<&str>,
    detail: bool,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Section>> {
    let unit = btc_unit_label(btc_unit);
    let node_heading = format!("Node performance ({unit})");
    let mut node = vec![
        fields([
            ("Connection", connection.to_owned()),
            ("From (inclusive)", crate::display::utc(report.from)),
            ("To (exclusive)", crate::display::utc(report.to)),
        ]),
        table(
            &[node_heading.as_str(), "Value"],
            node_rows(&report.node, detail, btc_unit)?,
        ),
    ];
    if !reasons.is_empty() {
        node.push(Block::Heading("Incomplete reasons".to_owned()));
        for reason in reasons {
            node.push(Block::Paragraph(format!("- {reason}")));
        }
    }
    if let Some(next) = next_command {
        node.push(Block::Paragraph(format!("Next: {next}")));
    }
    push_fractional_sat_note(&mut node, btc_unit, report_has_sub_satoshi(report));
    let Some(channels) = &report.channels else {
        return Ok(vec![section("Node", node)]);
    };
    node.push(Block::Paragraph(format!(
        "Channel attribution status: {}",
        channels.status.as_str()
    )));
    let mut sections = vec![section("Node", node)];
    append_channels(&mut sections, channels, detail, btc_unit)?;
    sections.push(unattributed_section(
        &channels.unattributed,
        detail,
        btc_unit,
    )?);
    Ok(sections)
}

pub(super) fn formatted_average_capital_pub(
    report: &NodeYieldReport,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Option<String>> {
    formatted_average_capital(report, btc_unit)
}

pub(super) fn signed_sat_pub(value: OperatingResult, btc_unit: BtcDisplayUnit) -> String {
    signed_sat(value, btc_unit)
}

fn append_channels(
    sections: &mut Vec<Section>,
    channels: &ChannelBreakdown,
    detail: bool,
    btc_unit: BtcDisplayUnit,
) -> CliResult<()> {
    if channels.rows.is_empty() {
        sections.push(section(
            "Channels",
            vec![Block::Paragraph("No channels in this period.".to_owned())],
        ));
        return Ok(());
    }
    if detail {
        append_detail_channels(sections, channels, btc_unit)?;
        return Ok(());
    }
    let unit = btc_unit_label(btc_unit);
    let routing_heading = format!("Routing income ({unit})");
    let liquidity_heading = format!("Liquidity fees ({unit})");
    let onchain_heading = format!("On-chain fees ({unit})");
    let net_heading = format!("Net ({unit})");
    let capital_heading = format!("Avg capital ({unit})");
    let headings = [
        "Channel",
        "State",
        routing_heading.as_str(),
        liquidity_heading.as_str(),
        onchain_heading.as_str(),
        net_heading.as_str(),
        capital_heading.as_str(),
        "Yield %",
    ];
    let mut rows = Vec::with_capacity(channels.rows.len());
    for row in &channels.rows {
        let profit = row.report.profit();
        let totals = profit.totals();
        let net = profit
            .complete_net()
            .map_or_else(|| "unknown".to_owned(), |value| signed_sat(value, btc_unit));
        let capital = formatted_average_capital(&row.report, btc_unit)?
            .unwrap_or_else(|| "unknown".to_owned());
        let yield_text = match row.report.outcome() {
            YieldOutcome::Available(value) => decimal(signed_ratio_decimal(value.percentage()?)?),
            YieldOutcome::Unavailable(reason) => unavailable_reason(reason).to_owned(),
            _ => "unknown".to_owned(),
        };
        rows.push(vec![
            row.funding.to_string(),
            state(row.state).to_owned(),
            sat_amount(totals.routing_income, btc_unit),
            sat_amount(totals.liquidity_cost, btc_unit),
            sat_amount(totals.lifecycle_mining_cost, btc_unit),
            net,
            capital,
            yield_text,
        ]);
    }
    sections.push(section("Channels", vec![table(&headings, rows)]));
    Ok(())
}

fn append_detail_channels(
    sections: &mut Vec<Section>,
    channels: &ChannelBreakdown,
    btc_unit: BtcDisplayUnit,
) -> CliResult<()> {
    let unit = btc_unit_label(btc_unit);
    let heading_label = format!("Channel performance ({unit})");
    let mut blocks = Vec::new();
    for row in &channels.rows {
        blocks.push(Block::Heading(format!(
            "{} ({})",
            row.funding,
            state(row.state)
        )));
        blocks.push(table(
            &[heading_label.as_str(), "Value"],
            node_rows(&row.report, true, btc_unit)?,
        ));
    }
    let mut heading = "Channels";
    while !blocks.is_empty() {
        let rest = blocks.split_off(blocks.len().min(MAX_SECTION_BLOCKS));
        sections.push(section(heading, blocks));
        blocks = rest;
        heading = "Channels (continued)";
    }
    Ok(())
}

fn unattributed_section(
    report: &NodeYieldReport,
    detail: bool,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Section> {
    let totals = report.profit().totals();
    let all_zero = totals.routing_income.value().is_zero()
        && totals.liquidity_cost.value().is_zero()
        && totals.lifecycle_mining_cost.value().is_zero()
        && totals.ordinary_payment_fee.value().is_zero()
        && totals.out_of_scope_cost.value().is_zero()
        && totals.unresolved_candidate.value().is_zero()
        && totals.unattributed_lifecycle_cost.value().is_zero();
    if !detail && all_zero && report.profit().complete_net().is_some() {
        return Ok(section(
            "Unattributed",
            vec![Block::Paragraph("No unattributed amounts.".to_owned())],
        ));
    }
    let unit = btc_unit_label(btc_unit);
    let heading = format!("Unattributed ({unit})");
    Ok(section(
        "Unattributed",
        vec![table(
            &[heading.as_str(), "Value"],
            node_rows(report, detail, btc_unit)?,
        )],
    ))
}

fn node_rows(
    report: &NodeYieldReport,
    detail: bool,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Vec<String>>> {
    let profit = report.profit();
    let totals = profit.totals();
    let mut rows = vec![
        row("Status", report.status().as_str().to_owned()),
        row(
            "Routing income",
            sat_amount(totals.routing_income, btc_unit),
        ),
        row(
            "Liquidity fees",
            sat_amount(totals.liquidity_cost, btc_unit),
        ),
        row(
            "On-chain fees",
            sat_amount(totals.lifecycle_mining_cost, btc_unit),
        ),
    ];
    for (label, value) in [
        ("Ordinary payment fees", totals.ordinary_payment_fee),
        ("Out-of-scope fees", totals.out_of_scope_cost),
        ("Unresolved fees", totals.unresolved_candidate),
        (
            "Unattributed on-chain fees",
            totals.unattributed_lifecycle_cost,
        ),
    ] {
        if detail || !value.value().is_zero() {
            rows.push(row(label, sat_amount(value, btc_unit)));
        }
    }
    if detail || profit.complete_net().is_none() {
        rows.push(row(
            "Known subtotal",
            signed_sat(profit.known_subtotal(), btc_unit),
        ));
    }
    rows.push(row(
        "Net result",
        profit
            .complete_net()
            .map_or_else(|| "unknown".to_owned(), |value| signed_sat(value, btc_unit)),
    ));
    rows.push(row(
        "Average capital",
        formatted_average_capital(report, btc_unit)?.unwrap_or_else(|| "unknown".to_owned()),
    ));
    match report.outcome() {
        YieldOutcome::Available(value) => {
            rows.push(row(
                "Annualized yield %",
                decimal(signed_ratio_decimal(value.percentage()?)?),
            ));
        }
        YieldOutcome::Unavailable(reason) => {
            rows.push(row("Annualized yield %", "unknown".to_owned()));
            rows.push(row(
                "Yield unavailable",
                unavailable_reason(reason).to_owned(),
            ));
        }
        _ => {
            rows.push(row("Annualized yield %", "unknown".to_owned()));
        }
    }
    Ok(rows)
}

fn formatted_average_capital(
    report: &NodeYieldReport,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Option<String>> {
    let Some(value) = report.capital().definitive_average()? else {
        return Ok(None);
    };
    let scaled = match btc_unit {
        BtcDisplayUnit::Sat => rounded(value, 3)?,
        BtcDisplayUnit::Msat => rounded(value.checked_mul(ExactRatio::new(MSATS_PER_SAT, 1)?)?, 0)?,
        BtcDisplayUnit::Btc => rounded(value.checked_mul(ExactRatio::new(1, SATS_PER_BTC)?)?, 8)?,
    };
    Ok(Some(decimal(scaled.normalize())))
}

fn report_has_sub_satoshi(report: &LightningPnlReport) -> bool {
    yield_has_sub_satoshi(&report.node)
        || report.channels.as_ref().is_some_and(|channels| {
            yield_has_sub_satoshi(&channels.unattributed)
                || channels
                    .rows
                    .iter()
                    .any(|channel| yield_has_sub_satoshi(&channel.report))
        })
}

fn yield_has_sub_satoshi(report: &NodeYieldReport) -> bool {
    let totals = report.profit().totals();
    has_sub_satoshi(totals.routing_income)
        || has_sub_satoshi(totals.liquidity_cost)
        || has_sub_satoshi(totals.lifecycle_mining_cost)
        || has_sub_satoshi(totals.ordinary_payment_fee)
        || has_sub_satoshi(totals.out_of_scope_cost)
        || has_sub_satoshi(totals.unresolved_candidate)
        || has_sub_satoshi(totals.unattributed_lifecycle_cost)
        || operating_has_sub_satoshi(report.profit().known_subtotal())
        || report
            .profit()
            .complete_net()
            .is_some_and(operating_has_sub_satoshi)
}

fn operating_has_sub_satoshi(value: OperatingResult) -> bool {
    match value {
        OperatingResult::Surplus(amount) | OperatingResult::Deficit(amount) => {
            has_sub_satoshi(amount)
        }
        _ => false,
    }
}

fn signed_sat(value: OperatingResult, btc_unit: BtcDisplayUnit) -> String {
    match value {
        OperatingResult::Surplus(amount) => sat_amount(amount, btc_unit),
        OperatingResult::Deficit(amount) => sat_negative(amount, btc_unit),
        _ => "unknown".to_owned(),
    }
}

fn row(label: &str, value: String) -> Vec<String> {
    vec![label.to_owned(), value]
}
