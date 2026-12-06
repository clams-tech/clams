#![doc = "Human report sections for directed external inflows, pairwise internal transfers and external outflows."]

use clams_engine::flows::{FlowsReceipt, NetworkFlows};
use clams_ledger::{Amount, AssetId, Timestamp, Zone};
use clams_reports::document::{Block, Section};

use super::FlowLabels;
use super::periods::PeriodFlows;
use crate::args::report::BtcDisplayUnit;
use crate::display::{has_sub_satoshi, zoned};
use crate::report::balance_text::{asset_amount, asset_label, is_satoshi_asset};
use crate::report::document::{fields, issues, push_fractional_sat_note, section, table};
use crate::report::journal_coverage;
use crate::storage::CliResult;

pub(super) const TITLE: &str = "Fund flows";

pub(super) fn sections(
    receipt: &FlowsReceipt,
    periods: &[PeriodFlows],
    labels: &FlowLabels,
    from: Option<Timestamp>,
    to: Timestamp,
    timezone: Zone,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Section>> {
    let mut out = receipt
        .networks
        .iter()
        .map(|network| network_section(network, labels, from, to, btc_unit))
        .collect::<Vec<_>>();
    if !periods.is_empty() {
        out.push(periods_section(periods, timezone));
    }
    if !receipt.issues.is_empty()
        || receipt.generation.issue_count != 0
        || !receipt.issue_evidence_complete
    {
        out.push(issues(
            &receipt.issues,
            receipt.generation.issue_count,
            receipt.issue_evidence_complete,
        )?);
    }
    Ok(out)
}

fn periods_section(periods: &[PeriodFlows], timezone: Zone) -> Section {
    let mut rows = Vec::new();
    for period in periods {
        if period.receipt.networks.is_empty() {
            rows.push(vec![
                zoned(period.from, timezone),
                zoned(period.to, timezone),
                "-".to_owned(),
                "0".to_owned(),
                "0".to_owned(),
                "0".to_owned(),
            ]);
            continue;
        }
        for net in &period.receipt.networks {
            rows.push(vec![
                zoned(period.from, timezone),
                zoned(period.to, timezone),
                net.network.clone(),
                net.report.external_inflows.len().to_string(),
                net.report.internal_transfers.len().to_string(),
                net.report.external_outflows.len().to_string(),
            ]);
        }
    }
    section(
        "Periods",
        vec![table(
            &["From", "To", "Network", "Inflows", "Transfers", "Outflows"],
            rows,
        )],
    )
}

fn network_section(
    network: &NetworkFlows,
    labels: &FlowLabels,
    from: Option<Timestamp>,
    to: Timestamp,
    btc_unit: BtcDisplayUnit,
) -> Section {
    let mut header = vec![("To (inclusive)", crate::display::utc(to))];
    if let Some(start) = from {
        header.insert(0, ("From (inclusive)", crate::display::utc(start)));
    }
    header.push(("Coverage", journal_coverage(network.coverage).to_owned()));
    let mut blocks = vec![fields(header)];
    append_external(
        &mut blocks,
        "External inflows",
        "No external inflows in this period.",
        &network.report.external_inflows,
        labels,
        btc_unit,
    );
    append_internal(&mut blocks, network, labels, btc_unit);
    append_external(
        &mut blocks,
        "External outflows",
        "No external outflows in this period.",
        &network.report.external_outflows,
        labels,
        btc_unit,
    );
    append_unmatched(&mut blocks, network, labels, btc_unit);
    let has_fraction = network
        .report
        .external_inflows
        .iter()
        .chain(&network.report.external_outflows)
        .any(|row| is_satoshi_fraction(labels, row.asset_id, row.amount))
        || network
            .report
            .internal_transfers
            .iter()
            .any(|row| is_satoshi_fraction(labels, row.asset_id, row.amount))
        || network
            .report
            .unmatched_clearing
            .iter()
            .any(|row| is_satoshi_fraction(labels, row.asset_id, row.amount));
    push_fractional_sat_note(&mut blocks, btc_unit, has_fraction);
    section(format!("Network: {}", network.network), blocks)
}

fn is_satoshi_fraction(labels: &FlowLabels, asset_id: AssetId, amount: Amount) -> bool {
    labels.asset(asset_id).is_some_and(is_satoshi_asset) && has_sub_satoshi(amount)
}

fn append_external(
    blocks: &mut Vec<Block>,
    heading: &str,
    empty_note: &str,
    rows: &[clams_reports::flows::ExternalFlow],
    labels: &FlowLabels,
    btc_unit: BtcDisplayUnit,
) {
    blocks.push(Block::Heading(heading.to_owned()));
    if rows.is_empty() {
        blocks.push(Block::Paragraph(empty_note.to_owned()));
        return;
    }
    let rendered = rows
        .iter()
        .map(|row| {
            vec![
                labels.account_label(row.account_id),
                labels.connection_label(row.connection_id),
                format_asset_amount(labels, row.asset_id, row.amount, btc_unit),
            ]
        })
        .collect();
    blocks.push(table(&["Account", "Connection", "Amount"], rendered));
}

fn append_internal(
    blocks: &mut Vec<Block>,
    network: &NetworkFlows,
    labels: &FlowLabels,
    btc_unit: BtcDisplayUnit,
) {
    blocks.push(Block::Heading("Internal transfers".to_owned()));
    if network.report.internal_transfers.is_empty() {
        blocks.push(Block::Paragraph(
            "No paired internal transfers in this period.".to_owned(),
        ));
        return;
    }
    let rendered = network
        .report
        .internal_transfers
        .iter()
        .map(|row| {
            vec![
                labels.connection_label(row.from_connection_id),
                labels.connection_label(row.to_connection_id),
                row.mechanism.as_str().to_owned(),
                row.count.to_string(),
                format_asset_amount(labels, row.asset_id, row.amount, btc_unit),
            ]
        })
        .collect();
    blocks.push(table(
        &["From", "To", "Mechanism", "Count", "Amount"],
        rendered,
    ));
}

fn append_unmatched(
    blocks: &mut Vec<Block>,
    network: &NetworkFlows,
    labels: &FlowLabels,
    btc_unit: BtcDisplayUnit,
) {
    if network.report.unmatched_clearing.is_empty() {
        return;
    }
    blocks.push(Block::Heading("Unmatched clearing".to_owned()));
    let rendered = network
        .report
        .unmatched_clearing
        .iter()
        .map(|row| {
            vec![
                labels.connection_label(row.connection_id),
                row.side.as_str().to_owned(),
                row.mechanism.as_str().to_owned(),
                row.count.to_string(),
                format_asset_amount(labels, row.asset_id, row.amount, btc_unit),
            ]
        })
        .collect();
    blocks.push(table(
        &["Connection", "Side", "Mechanism", "Count", "Amount"],
        rendered,
    ));
}

fn format_asset_amount(
    labels: &FlowLabels,
    asset_id: AssetId,
    amount: Amount,
    btc_unit: BtcDisplayUnit,
) -> String {
    match labels.asset(asset_id) {
        Some(asset) => format!(
            "{} {}",
            asset_amount(amount, asset, btc_unit),
            asset_label(asset, btc_unit)
        ),
        None => crate::display::amount(amount),
    }
}
