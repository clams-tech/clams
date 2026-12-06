#![doc = "The balance sheet document, shown on the terminal and drawn as a PDF: each network's status, summary and statement sections, then retained issues."]

mod detail;
mod statement;

use clams_chart::NormalBalance;
use clams_engine::EngineRead;
use clams_engine::balance_sheet::{BalanceSheetReceipt, NetworkBalanceSheet};
use clams_rates::FiatCode;
use clams_reports::{
    AssetMetadata,
    balance_sheet::BalanceSheetAssetTotals,
    document::{Block, Section},
};

use super::balance_sheet_json::network_fiat_valuations;
use super::balance_text::{asset_balance, asset_label, origin_text, rows_have_sub_satoshi};
use super::document::{fields, issues, push_fractional_sat_note, section, table};
use super::fiat::FiatPricer;
use super::{balance_status, journal_coverage};
use crate::args::report::BtcDisplayUnit;
use crate::storage::CliResult;

#[doc = "The document title of a balance sheet."]
pub(super) const TITLE: &str = "Balance sheet";

#[doc = "How the detailed account tree reads, shared with balance history."]
pub(super) const TREE_NOTE: &str = "Each balance includes the account's subaccounts. Assets and expenses are positive as debits; liabilities, equity and income are positive as credits.";

#[doc = "How breakdown rows read, shown above a tree broken down by connection or instrument."]
pub(super) const BREAKDOWN_NOTE: &str =
    "Rows under an account split the account's own postings by connection or instrument.";

#[doc = "Standard balance sheet or detailed view with lifetime movements and earnings accounts."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BalanceSheetMode {
    #[doc = "Assets, liabilities and equity ending balances with unclosed earnings rolled into equity."]
    Standard,
    #[doc = "Includes opening, debit and credit columns plus the income and expense breakdown."]
    Detail,
}

#[doc = "Presentation choices for human and PDF balance-sheet output."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BalanceSheetDisplay {
    #[doc = "Standard balance sheet or detailed breakdown."]
    pub mode: BalanceSheetMode,
    #[doc = "Display unit for satoshi-denominated Bitcoin assets."]
    pub btc_unit: BtcDisplayUnit,
}

#[doc = "The sections of a balance sheet."]
pub(super) fn sections(
    read: &EngineRead<'_>,
    receipt: &BalanceSheetReceipt,
    other_network_issues: &[clams_engine::api::JournalIssue],
    assets: &[AssetMetadata],
    fiats: &[FiatCode],
    display: BalanceSheetDisplay,
) -> CliResult<Vec<Section>> {
    let mut pricer = FiatPricer::default();
    let mut sections = receipt
        .networks
        .iter()
        .map(|network| network_section(read, &mut pricer, receipt, assets, network, fiats, display))
        .collect::<CliResult<Vec<_>>>()?;
    sections.push(issues_section(receipt, other_network_issues)?);
    Ok(sections)
}

fn issues_section(
    receipt: &BalanceSheetReceipt,
    other_network_issues: &[clams_engine::api::JournalIssue],
) -> CliResult<Section> {
    let other_note = (!other_network_issues.is_empty()).then(|| {
        let count = other_network_issues.len();
        let noun = if count == 1 { "issue" } else { "issues" };
        format!(
            "Other networks in this book have {count} accounting {noun} not affecting this filtered view; run clams journals issues list to inspect."
        )
    });
    if receipt.issues.is_empty()
        && receipt.issue_evidence_complete
        && (receipt.generation.issue_count == 0 || !other_network_issues.is_empty())
    {
        let mut blocks = vec![Block::Paragraph(if other_note.is_some() {
            "No accounting issues for the selected network.".to_owned()
        } else {
            "No accounting issues.".to_owned()
        })];
        if let Some(note) = other_note {
            blocks.push(Block::Paragraph(note));
        }
        return Ok(section("Issues", blocks));
    }
    let declared = u64::try_from(receipt.issues.len()).unwrap_or(receipt.generation.issue_count);
    let mut rendered = issues(
        &receipt.issues,
        if other_network_issues.is_empty() {
            receipt.generation.issue_count
        } else {
            declared
        },
        receipt.issue_evidence_complete,
    )?;
    if let Some(note) = other_note {
        rendered.blocks.push(Block::Paragraph(note));
    }
    Ok(rendered)
}

fn network_section(
    read: &EngineRead<'_>,
    pricer: &mut FiatPricer,
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
    network: &NetworkBalanceSheet,
    fiats: &[FiatCode],
    display: BalanceSheetDisplay,
) -> CliResult<Section> {
    let balances = network.report.account_balances();
    let totals = network.report.totals();
    let summary_fields = header_fields(receipt, assets, balances, totals, display.btc_unit);
    let mut blocks = vec![
        fields(summary_fields),
        Block::Heading("Summary".to_owned()),
        summary_table(totals, display),
    ];
    if !fiats.is_empty() {
        let valuations = network_fiat_valuations(read, pricer, balances.as_of(), totals, fiats)?;
        blocks.push(Block::Heading("Fiat valuation".to_owned()));
        blocks.push(fiat_summary_table(&valuations, fiats));
    }
    if !network.warnings.is_empty() {
        blocks.push(Block::Heading("Warnings".to_owned()));
        blocks.push(warnings_table(&network.warnings));
    }
    let scopes = crate::connection::scan_scope::for_network(read, &network.network)?;
    if !scopes.is_empty() {
        blocks.push(Block::Heading("Scan scope".to_owned()));
        blocks.push(table(
            &["Connection", "Configured scan scope"],
            scopes
                .into_iter()
                .map(|item| vec![item.label, item.summary])
                .collect(),
        ));
    }
    match display.mode {
        BalanceSheetMode::Standard => {
            statement::append_blocks(&mut blocks, balances, totals, display.btc_unit);
        }
        BalanceSheetMode::Detail => {
            detail::append_blocks(&mut blocks, balances, display.btc_unit);
        }
    }
    push_fractional_sat_note(
        &mut blocks,
        display.btc_unit,
        rows_have_sub_satoshi(balances.accounts()),
    );
    Ok(section(format!("Network: {}", network.network), blocks))
}

fn fiat_summary_table(
    valuations: &serde_json::Map<String, serde_json::Value>,
    fiats: &[FiatCode],
) -> Block {
    let mut headings = vec!["Line".to_owned()];
    for fiat in fiats {
        headings.push(fiat.as_str().to_owned());
    }
    let heading_refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    let lines = [
        ("Assets", "assets"),
        ("Liabilities", "liabilities"),
        ("Equity", "equity"),
        ("Unclosed Earnings", "unclosed_earnings"),
        ("Total Equity", "total_equity"),
    ];
    let mut rows = Vec::with_capacity(lines.len());
    for (label, field) in lines {
        let mut row = vec![label.to_owned()];
        for fiat in fiats {
            let cell = valuations
                .get(fiat.as_str())
                .and_then(|entry| entry.get(field))
                .map_or_else(
                    || "unpriced".to_owned(),
                    |val| {
                        val.get("value")
                            .and_then(serde_json::Value::as_str)
                            .map_or_else(
                                || {
                                    let status = val
                                        .get("status")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or("missing");
                                    format!("unpriced ({status})")
                                },
                                crate::display::decimal_text,
                            )
                    },
                );
            row.push(cell);
        }
        rows.push(row);
    }
    table(&heading_refs, rows)
}

fn header_fields(
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
    balances: &clams_reports::account_balances::AccountBalancesReport,
    totals: &[BalanceSheetAssetTotals],
    btc_unit: BtcDisplayUnit,
) -> Vec<(&'static str, String)> {
    let mut pairs = vec![
        ("Cutoff (inclusive)", crate::display::utc(balances.as_of())),
        ("Status", balance_status(balances.status()).to_owned()),
        ("Coverage", journal_coverage(balances.coverage()).to_owned()),
        ("Origin", origin_text(balances.origin())),
        (
            "Assets",
            assets
                .iter()
                .map(|asset| asset_label(asset, btc_unit))
                .collect::<Vec<_>>()
                .join(", "),
        ),
    ];
    if !totals.is_empty() {
        let text = if totals.iter().all(|total| total.residual().is_zero()) {
            "balanced (Assets = Liabilities + Equity)"
        } else {
            "unbalanced (non-zero residual)"
        };
        pairs.push(("Equation", text.to_owned()));
    }
    if receipt.excluded_journals > 0 {
        pairs.push(("Excluded journals", receipt.excluded_journals.to_string()));
    }
    pairs
}

fn summary_table(totals: &[BalanceSheetAssetTotals], display: BalanceSheetDisplay) -> Block {
    if totals.is_empty() {
        return Block::Paragraph("No asset has a balance.".to_owned());
    }
    let show_residual = totals.iter().any(|total| !total.residual().is_zero());
    let mut headings = match display.mode {
        BalanceSheetMode::Standard => vec!["Asset", "Assets", "Liabilities", "Total Equity"],
        BalanceSheetMode::Detail => vec![
            "Asset",
            "Assets",
            "Liabilities",
            "Equity",
            "Unclosed earnings",
            "Total Equity",
        ],
    };
    if show_residual {
        headings.push("Residual");
    }
    let rows = totals
        .iter()
        .map(|total| summary_row(total, display, show_residual))
        .collect();
    table(&headings, rows)
}

fn summary_row(
    total: &BalanceSheetAssetTotals,
    display: BalanceSheetDisplay,
    show_residual: bool,
) -> Vec<String> {
    let asset = total.asset();
    let unit = display.btc_unit;
    let mut cells = vec![
        asset_label(asset, unit),
        asset_balance(total.assets(), NormalBalance::Debit, asset, unit),
        asset_balance(total.liabilities(), NormalBalance::Credit, asset, unit),
    ];
    if matches!(display.mode, BalanceSheetMode::Detail) {
        cells.push(asset_balance(
            total.equity(),
            NormalBalance::Credit,
            asset,
            unit,
        ));
        cells.push(asset_balance(
            total.unclosed_earnings(),
            NormalBalance::Credit,
            asset,
            unit,
        ));
    }
    cells.push(asset_balance(
        total.total_equity(),
        NormalBalance::Credit,
        asset,
        unit,
    ));
    if show_residual {
        cells.push(asset_balance(
            total.residual(),
            NormalBalance::Debit,
            asset,
            unit,
        ));
    }
    cells
}

fn warnings_table(warnings: &[clams_engine::balance_sheet::BalanceSheetWarning]) -> Block {
    let rows = warnings
        .iter()
        .map(|warning| {
            vec![
                warning
                    .connection_label
                    .clone()
                    .unwrap_or_else(|| "-".to_owned()),
                warning.detail.clone(),
                warning.next_action.clone(),
            ]
        })
        .collect();
    table(&["Wallet", "Reason", "Next step"], rows)
}
