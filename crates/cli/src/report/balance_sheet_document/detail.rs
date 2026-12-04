#![doc = "Detailed balance-sheet account tables with lifetime debits, credits, opening balances and income/expense breakdown."]

use clams_chart::{AccountKind, NormalBalance};
use clams_ledger::balances::BalanceOrigin;
use clams_reports::{
    AssetMetadata,
    account_balances::{
        AccountAssetRow, AccountBalanceRow, AccountBalancesReport, BalanceQuantities,
    },
    document::Block,
};

use super::{BREAKDOWN_NOTE, TREE_NOTE};
use crate::args::report::BtcDisplayUnit;
use crate::report::balance_text::{
    OWN_POSTINGS, asset_amount, asset_balance, asset_label, connection_text, indented, tree,
};
use crate::report::document::table;

#[doc = "Column headings of detailed account tables; Opening is left out when the history starts from a known zero."]
const DETAIL_HEADINGS: [&str; 6] = [
    "Account", "Asset", "Opening", "Debits", "Credits", "Balance",
];

#[doc = "Whether detailed tables show opening balances: only an opening snapshot or unknown origin has any to show."]
#[derive(Clone, Copy)]
enum Opening {
    Shown,
    Hidden,
}

#[doc = "Appends detailed account tables in canonical statement order plus the unclosed earnings breakdown."]
pub(super) fn append_blocks(
    blocks: &mut Vec<Block>,
    balances: &AccountBalancesReport,
    btc_unit: BtcDisplayUnit,
) {
    let has_any = balances
        .accounts()
        .iter()
        .any(|row| !row.assets().is_empty());
    if !has_any {
        blocks.push(Block::Heading("Accounts".to_owned()));
        blocks.push(Block::Paragraph("No account has postings.".to_owned()));
        return;
    }
    blocks.push(Block::Paragraph(TREE_NOTE.to_owned()));
    if balances.accounts().iter().any(has_breakdown) {
        blocks.push(Block::Paragraph(BREAKDOWN_NOTE.to_owned()));
    }
    let opening = match balances.origin() {
        BalanceOrigin::Inception => Opening::Hidden,
        BalanceOrigin::Opening { .. } | BalanceOrigin::Unknown | _ => Opening::Shown,
    };
    let headings = DETAIL_HEADINGS
        .into_iter()
        .filter(|heading| matches!(opening, Opening::Shown) || *heading != "Opening")
        .collect::<Vec<_>>();
    for (title, kinds) in [
        ("Assets", &[AccountKind::Asset][..]),
        ("Liabilities", &[AccountKind::Liability][..]),
        ("Equity", &[AccountKind::Equity][..]),
        (
            "Unclosed Earnings Breakdown",
            &[AccountKind::Income, AccountKind::Expense][..],
        ),
    ] {
        let rows = section_rows(balances, kinds, opening, btc_unit);
        if !rows.is_empty() {
            blocks.push(Block::Heading(title.to_owned()));
            blocks.push(table(&headings, rows));
        }
    }
}

fn section_rows(
    balances: &AccountBalancesReport,
    kinds: &[AccountKind],
    opening: Opening,
    btc_unit: BtcDisplayUnit,
) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    for &kind in kinds {
        let matching = balances
            .accounts()
            .iter()
            .filter(|row| row.account().kind() == kind && !row.assets().is_empty())
            .cloned()
            .collect::<Vec<_>>();
        for (row, depth) in tree(&matching) {
            rows.extend(account_rows(row, depth, opening, btc_unit));
        }
    }
    rows
}

fn has_breakdown(row: &AccountBalanceRow) -> bool {
    row.assets()
        .iter()
        .any(|asset| !asset.connections().is_empty())
}

fn account_rows(
    row: &AccountBalanceRow,
    depth: usize,
    opening: Opening,
    btc_unit: BtcDisplayUnit,
) -> Vec<Vec<String>> {
    let account = row.account();
    let label = indented(account.label().as_str(), depth);
    let normal = account.normal_balance();
    row.assets()
        .iter()
        .flat_map(|asset_row| {
            let meta = asset_row.asset();
            asset_entries(asset_row, &label, depth.saturating_add(1))
                .into_iter()
                .map(|(entry_label, quantities)| {
                    quantity_row(entry_label, meta, quantities, normal, opening, btc_unit)
                })
        })
        .collect()
}

fn asset_entries(
    asset: &AccountAssetRow,
    label: &str,
    child_depth: usize,
) -> Vec<(String, BalanceQuantities)> {
    let mut rows = vec![(label.to_owned(), asset.subtree())];
    if let Some(direct) = asset.direct()
        && direct != asset.subtree()
    {
        rows.push((indented(OWN_POSTINGS, child_depth), direct));
    }
    rows.extend(asset.connections().iter().map(|connection| {
        (
            indented(&connection_text(connection), child_depth),
            connection.quantities(),
        )
    }));
    rows
}

fn quantity_row(
    label: String,
    asset: &AssetMetadata,
    quantities: BalanceQuantities,
    normal: NormalBalance,
    opening: Opening,
    btc_unit: BtcDisplayUnit,
) -> Vec<String> {
    let mut cells = vec![label, asset_label(asset, btc_unit)];
    if matches!(opening, Opening::Shown) {
        cells.push(quantities.opening().map_or_else(
            || "unknown".to_owned(),
            |value| asset_balance(value, normal, asset, btc_unit),
        ));
    }
    cells.extend([
        asset_amount(quantities.movement_debits(), asset, btc_unit),
        asset_amount(quantities.movement_credits(), asset, btc_unit),
        asset_balance(quantities.observed_net(), normal, asset, btc_unit),
    ]);
    cells
}
