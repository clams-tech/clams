#![doc = "Human and PDF sections for the all-nodes Lightning operating profit summary."]

use clams_ledger::ExactRatio;
use clams_reports::document::{Block, Section};
use clams_reports::lightning_yield::{YieldOutcome, rounded, signed_ratio_decimal};

use super::super::document::{self, formatted_average_capital_pub, signed_sat_pub};
use super::super::unavailable_reason;
use super::{FleetTotals, NodeEntry};
use crate::args::report::{BtcDisplayUnit, LightningPnlArgs};
use crate::display::{btc_unit_label, decimal, sat_amount};
use crate::report::document::{section, table};
use crate::storage::CliResult;

pub(super) fn fleet_sections(
    entries: &[NodeEntry],
    totals: &FleetTotals,
    reasons: &[String],
    fleet_next: Option<&str>,
    args: &LightningPnlArgs,
) -> CliResult<Vec<Section>> {
    let btc_unit = args.btc_unit;
    let unit = btc_unit_label(btc_unit);
    let summary_heading = format!("Fleet total ({unit})");
    let mut summary_rows = vec![
        vec!["Status".to_owned(), totals.status.as_str().to_owned()],
        vec!["Nodes".to_owned(), entries.len().to_string()],
        vec![
            "Routing income".to_owned(),
            sat_amount(totals.routing_income, btc_unit),
        ],
        vec![
            "Liquidity fees".to_owned(),
            sat_amount(totals.liquidity_fees, btc_unit),
        ],
        vec![
            "On-chain fees".to_owned(),
            sat_amount(totals.onchain_fees, btc_unit),
        ],
        vec![
            "Known subtotal".to_owned(),
            signed_sat_pub(totals.known_subtotal, btc_unit),
        ],
        vec![
            "Net result".to_owned(),
            totals
                .net_result
                .map_or_else(|| "unknown".to_owned(), |v| signed_sat_pub(v, btc_unit)),
        ],
    ];
    if let Some(cap) = totals.average_capital {
        summary_rows.push(vec![
            "Average capital".to_owned(),
            format_ratio(cap, btc_unit)?,
        ]);
    }
    let mut blocks = vec![table(&[summary_heading.as_str(), "Value"], summary_rows)];
    if !reasons.is_empty() {
        blocks.push(Block::Heading("Incomplete reasons".to_owned()));
        for reason in reasons {
            blocks.push(Block::Paragraph(format!("- {reason}")));
        }
    }
    if let Some(next) = fleet_next {
        blocks.push(Block::Paragraph(format!("Next: {next}")));
    }
    let mut sections = vec![section("All Lightning nodes", blocks)];
    sections.push(nodes_table_section(entries, btc_unit)?);
    if args.detail || args.channels {
        for entry in entries {
            sections.extend(document::sections(
                &entry.label,
                &entry.report,
                &entry.reasons,
                entry.next_command.as_deref(),
                args.detail,
                btc_unit,
            )?);
        }
    }
    Ok(sections)
}

fn nodes_table_section(entries: &[NodeEntry], btc_unit: BtcDisplayUnit) -> CliResult<Section> {
    let unit = btc_unit_label(btc_unit);
    let headings = [
        "Node".to_owned(),
        "Status".to_owned(),
        format!("Routing ({unit})"),
        format!("Liquidity ({unit})"),
        format!("On-chain ({unit})"),
        format!("Net ({unit})"),
        format!("Avg capital ({unit})"),
        "Yield %".to_owned(),
    ];
    let heading_refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    let mut rows = Vec::with_capacity(entries.len());
    for entry in entries {
        let profit = entry.report.node.profit();
        let totals = profit.totals();
        let net = profit
            .complete_net()
            .map_or_else(|| "unknown".to_owned(), |v| signed_sat_pub(v, btc_unit));
        let cap = formatted_average_capital_pub(&entry.report.node, btc_unit)?
            .unwrap_or_else(|| "unknown".to_owned());
        let yield_text = match entry.report.node.outcome() {
            YieldOutcome::Available(value) => decimal(signed_ratio_decimal(value.percentage()?)?),
            YieldOutcome::Unavailable(reason) => unavailable_reason(reason).to_owned(),
            _ => "unknown".to_owned(),
        };
        rows.push(vec![
            entry.label.clone(),
            entry.report.node.status().as_str().to_owned(),
            sat_amount(totals.routing_income, btc_unit),
            sat_amount(totals.liquidity_cost, btc_unit),
            sat_amount(totals.lifecycle_mining_cost, btc_unit),
            net,
            cap,
            yield_text,
        ]);
    }
    Ok(section("By node", vec![table(&heading_refs, rows)]))
}

fn format_ratio(value: ExactRatio, btc_unit: BtcDisplayUnit) -> CliResult<String> {
    let scaled = match btc_unit {
        BtcDisplayUnit::Sat => rounded(value, 3)?,
        BtcDisplayUnit::Msat => rounded(value.checked_mul(ExactRatio::new(1_000, 1)?)?, 0)?,
        BtcDisplayUnit::Btc => rounded(value.checked_mul(ExactRatio::new(1, 100_000_000)?)?, 8)?,
    };
    Ok(decimal(scaled.normalize()))
}
