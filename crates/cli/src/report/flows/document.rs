#![doc = "Human report sections for directed external inflows, pairwise internal transfers and external outflows."]

use clams_engine::EngineRead;
use clams_engine::flows::{FlowsReceipt, NetworkFlows};
use clams_ledger::{Amount, AssetId, Timestamp, Zone};
use clams_rates::FiatCode;
use clams_reports::document::{Block, Section};

use super::FlowLabels;
use super::periods::PeriodFlows;
use crate::args::report::BtcDisplayUnit;
use crate::display::{has_sub_satoshi, zoned};
use crate::report::balance_text::{asset_amount, asset_label, is_satoshi_asset};
use crate::report::document::{fields, issues, push_fractional_sat_note, section, table};
use crate::report::fiat::FiatPricer;
use crate::report::journal_coverage;
use crate::storage::CliResult;

pub(super) const TITLE: &str = "Fund flows";

pub(super) struct FlowsDocumentInput<'a> {
    pub read: &'a EngineRead<'a>,
    pub receipt: &'a FlowsReceipt,
    pub periods: &'a [PeriodFlows],
    pub labels: &'a FlowLabels,
    pub fiats: &'a [FiatCode],
    pub from: Option<Timestamp>,
    pub to: Timestamp,
    pub timezone: Zone,
    pub btc_unit: BtcDisplayUnit,
}

pub(super) fn sections(input: &FlowsDocumentInput<'_>) -> CliResult<Vec<Section>> {
    let mut pricer = FiatPricer::default();
    let mut out = Vec::with_capacity(input.receipt.networks.len());
    for network in &input.receipt.networks {
        out.push(network_section(input, &mut pricer, network)?);
    }
    if !input.periods.is_empty() {
        out.push(periods_section(input.periods, input.timezone));
    }
    if !input.receipt.issues.is_empty()
        || input.receipt.generation.issue_count != 0
        || !input.receipt.issue_evidence_complete
    {
        out.push(issues(
            &input.receipt.issues,
            input.receipt.generation.issue_count,
            input.receipt.issue_evidence_complete,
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
    input: &FlowsDocumentInput<'_>,
    pricer: &mut FiatPricer,
    network: &NetworkFlows,
) -> CliResult<Section> {
    let mut header = vec![("To (exclusive)", crate::display::utc(input.to))];
    if let Some(start) = input.from {
        header.insert(0, ("From (inclusive)", crate::display::utc(start)));
    }
    header.push(("Coverage", journal_coverage(network.coverage).to_owned()));
    let mut blocks = vec![fields(header)];
    append_external(
        &mut blocks,
        "External inflows",
        "No external inflows in this period.",
        &network.report.external_inflows,
        input,
        pricer,
    )?;
    append_internal(&mut blocks, network, input, pricer)?;
    append_external(
        &mut blocks,
        "External outflows",
        "No external outflows in this period.",
        &network.report.external_outflows,
        input,
        pricer,
    )?;
    append_unmatched(&mut blocks, network, input.labels, input.btc_unit);
    let has_fraction = network
        .report
        .external_inflows
        .iter()
        .chain(&network.report.external_outflows)
        .any(|row| is_satoshi_fraction(input.labels, row.asset_id, row.amount))
        || network
            .report
            .internal_transfers
            .iter()
            .any(|row| is_satoshi_fraction(input.labels, row.asset_id, row.amount))
        || network
            .report
            .unmatched_clearing
            .iter()
            .any(|row| is_satoshi_fraction(input.labels, row.asset_id, row.amount));
    push_fractional_sat_note(&mut blocks, input.btc_unit, has_fraction);
    Ok(section(format!("Network: {}", network.network), blocks))
}

fn is_satoshi_fraction(labels: &FlowLabels, asset_id: AssetId, amount: Amount) -> bool {
    labels.asset(asset_id).is_some_and(is_satoshi_asset) && has_sub_satoshi(amount)
}

fn fiat_cells(
    input: &FlowsDocumentInput<'_>,
    pricer: &mut FiatPricer,
    asset_id: AssetId,
    amount: Amount,
) -> CliResult<Vec<String>> {
    let code = input
        .labels
        .asset(asset_id)
        .map(clams_reports::AssetMetadata::code);
    let mut cells = Vec::with_capacity(input.fiats.len());
    for fiat in input.fiats {
        let cell = pricer
            .value_asset(input.read, fiat, input.to, code, amount.value(), None)?
            .and_then(|v| v.formatted_value().transpose())
            .transpose()?
            .unwrap_or_else(|| "-".to_owned());
        cells.push(cell);
    }
    Ok(cells)
}

fn append_external(
    blocks: &mut Vec<Block>,
    heading: &str,
    empty_note: &str,
    rows: &[clams_reports::flows::ExternalFlow],
    input: &FlowsDocumentInput<'_>,
    pricer: &mut FiatPricer,
) -> CliResult<()> {
    blocks.push(Block::Heading(heading.to_owned()));
    if rows.is_empty() {
        blocks.push(Block::Paragraph(empty_note.to_owned()));
        return Ok(());
    }
    let mut headings: Vec<&str> = vec!["Account", "Connection", "Amount"];
    for fiat in input.fiats {
        headings.push(fiat.as_str());
    }
    let mut rendered = Vec::with_capacity(rows.len());
    for row in rows {
        let mut cells = vec![
            input.labels.account_label(row.account_id),
            input.labels.connection_label(row.connection_id),
            format_asset_amount(input.labels, row.asset_id, row.amount, input.btc_unit),
        ];
        cells.extend(fiat_cells(input, pricer, row.asset_id, row.amount)?);
        rendered.push(cells);
    }
    blocks.push(table(&headings, rendered));
    Ok(())
}

fn append_internal(
    blocks: &mut Vec<Block>,
    network: &NetworkFlows,
    input: &FlowsDocumentInput<'_>,
    pricer: &mut FiatPricer,
) -> CliResult<()> {
    blocks.push(Block::Heading("Internal transfers".to_owned()));
    if network.report.internal_transfers.is_empty() {
        blocks.push(Block::Paragraph(
            "No paired internal transfers in this period.".to_owned(),
        ));
        return Ok(());
    }
    let mut headings: Vec<&str> = vec!["From", "To", "Mechanism", "Count", "Amount"];
    for fiat in input.fiats {
        headings.push(fiat.as_str());
    }
    let mut rendered = Vec::with_capacity(network.report.internal_transfers.len());
    for row in &network.report.internal_transfers {
        let mut cells = vec![
            input.labels.connection_label(row.from_connection_id),
            input.labels.connection_label(row.to_connection_id),
            row.mechanism.as_str().to_owned(),
            row.count.to_string(),
            format_asset_amount(input.labels, row.asset_id, row.amount, input.btc_unit),
        ];
        cells.extend(fiat_cells(input, pricer, row.asset_id, row.amount)?);
        rendered.push(cells);
    }
    blocks.push(table(&headings, rendered));
    Ok(())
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
