#![doc = "The balance sheet document, shown on the terminal and drawn as a PDF: each network's cutoff, status and origin, its asset totals and its account tree, then the retained issues."]

use clams_chart::NormalBalance;
use clams_engine::balance_sheet::{BalanceSheetReceipt, NetworkBalanceSheet};
use clams_ledger::balances::BalanceOrigin;
use clams_reports::{
    AssetMetadata,
    account_balances::{AccountAssetRow, AccountBalanceRow, BalanceQuantities},
    document::{Block, Section},
};

use super::balance_text::{OWN_POSTINGS, asset_text, connection_text, indented, origin_text, tree};
use super::document::{fields, issues, section, table};
use super::{balance_status, journal_coverage};
use crate::display::{amount, balance};
use crate::storage::CliResult;

#[doc = "The document title of a balance sheet."]
pub(super) const TITLE: &str = "Balance sheet";

#[doc = "Column headings of the account tree; Opening is left out when the history starts from a known zero."]
const ACCOUNT_HEADINGS: [&str; 6] = [
    "Account", "Asset", "Opening", "Debits", "Credits", "Balance",
];

#[doc = "Whether the account tree shows opening balances: only an opening snapshot or unknown origin has any to show."]
#[derive(Clone, Copy)]
enum Opening {
    Shown,
    Hidden,
}

#[doc = "Column headings of the asset totals."]
const TOTAL_HEADINGS: [&str; 6] = [
    "Asset",
    "Assets",
    "Liabilities",
    "Equity",
    "Unclosed earnings",
    "Residual",
];

#[doc = "How the account tree reads, shown above it."]
pub(super) const TREE_NOTE: &str = "Each balance includes the account's subaccounts. Assets and expenses are positive as debits; liabilities, equity and income are positive as credits.";

#[doc = "How breakdown rows read, shown above a tree broken down by connection or instrument."]
const BREAKDOWN_NOTE: &str =
    "Rows under an account split the account's own postings by connection or instrument.";

#[doc = "The sections of a balance sheet."]
pub(super) fn sections(
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
) -> CliResult<Vec<Section>> {
    let mut sections = receipt
        .networks
        .iter()
        .map(|network| network_section(receipt, assets, network))
        .collect::<Vec<_>>();
    sections.push(issues(
        &receipt.issues,
        receipt.generation.issue_count,
        receipt.issue_evidence_complete,
    )?);
    Ok(sections)
}

fn network_section(
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
    network: &NetworkBalanceSheet,
) -> Section {
    let balances = network.report.account_balances();
    let summary = vec![
        ("Cutoff (inclusive)", crate::display::utc(balances.as_of())),
        ("Status", balance_status(balances.status()).to_owned()),
        ("Coverage", journal_coverage(balances.coverage()).to_owned()),
        ("Origin", origin_text(balances.origin())),
        (
            "Assets",
            assets.iter().map(asset_text).collect::<Vec<_>>().join(", "),
        ),
        ("Excluded journals", receipt.excluded_journals.to_string()),
    ];
    let totals = network
        .report
        .totals()
        .iter()
        .map(|total| {
            vec![
                asset_text(total.asset()),
                balance(total.assets(), NormalBalance::Debit),
                balance(total.liabilities(), NormalBalance::Credit),
                balance(total.equity(), NormalBalance::Credit),
                balance(total.unclosed_earnings(), NormalBalance::Credit),
                balance(total.residual(), NormalBalance::Debit),
            ]
        })
        .collect::<Vec<_>>();
    let opening = match balances.origin() {
        BalanceOrigin::Inception => Opening::Hidden,
        BalanceOrigin::Opening { .. } | BalanceOrigin::Unknown => Opening::Shown,
    };
    let rows = tree(balances.accounts())
        .into_iter()
        .flat_map(|(row, depth)| account_rows(row, depth, opening))
        .collect::<Vec<_>>();
    let mut blocks = vec![fields(summary), Block::Heading("Totals".to_owned())];
    blocks.push(if totals.is_empty() {
        Block::Paragraph("No asset has a balance.".to_owned())
    } else {
        table(&TOTAL_HEADINGS, totals)
    });
    blocks.push(Block::Heading("Accounts".to_owned()));
    if rows.is_empty() {
        blocks.push(Block::Paragraph("No account has postings.".to_owned()));
    } else {
        blocks.push(Block::Paragraph(TREE_NOTE.to_owned()));
        if balances.accounts().iter().any(has_breakdown) {
            blocks.push(Block::Paragraph(BREAKDOWN_NOTE.to_owned()));
        }
        let headings = ACCOUNT_HEADINGS
            .into_iter()
            .filter(|heading| matches!(opening, Opening::Shown) || *heading != "Opening")
            .collect::<Vec<_>>();
        blocks.push(table(&headings, rows));
    }
    section(format!("Network: {}", network.network), blocks)
}

fn has_breakdown(row: &AccountBalanceRow) -> bool {
    row.assets()
        .iter()
        .any(|asset| !asset.connections().is_empty())
}

#[doc = "An account's rows: its balance in each asset, its own postings where they differ, and its breakdown rows. An account with no postings has none."]
fn account_rows(row: &AccountBalanceRow, depth: usize, opening: Opening) -> Vec<Vec<String>> {
    let account = row.account();
    let label = indented(account.label().as_str(), depth);
    let normal = account.normal_balance();
    row.assets()
        .iter()
        .flat_map(|asset| {
            asset_rows(asset, &label, depth.saturating_add(1))
                .into_iter()
                .map(|(label, asset, quantities)| {
                    quantity_row(label, asset, quantities, normal, opening)
                })
        })
        .collect()
}

fn asset_rows(
    asset: &AccountAssetRow,
    label: &str,
    child_depth: usize,
) -> Vec<(String, String, BalanceQuantities)> {
    let name = asset_text(asset.asset());
    let mut rows = vec![(label.to_owned(), name.clone(), asset.subtree())];
    if let Some(direct) = asset.direct()
        && direct != asset.subtree()
    {
        rows.push((indented(OWN_POSTINGS, child_depth), name.clone(), direct));
    }
    rows.extend(asset.connections().iter().map(|connection| {
        (
            indented(&connection_text(connection), child_depth),
            name.clone(),
            connection.quantities(),
        )
    }));
    rows
}

#[doc = "One row of the account tree under [`ACCOUNT_HEADINGS`]."]
fn quantity_row(
    label: String,
    asset: String,
    quantities: BalanceQuantities,
    normal: NormalBalance,
    opening: Opening,
) -> Vec<String> {
    let mut cells = vec![label, asset];
    if matches!(opening, Opening::Shown) {
        cells.push(
            quantities
                .opening()
                .map_or_else(|| "unknown".to_owned(), |opening| balance(opening, normal)),
        );
    }
    cells.extend([
        amount(quantities.movement_debits()),
        amount(quantities.movement_credits()),
        balance(quantities.observed_net(), normal),
    ]);
    cells
}
