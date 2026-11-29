#![doc = "Standard balance-sheet statement sections (Assets, Liabilities and Equity) with multi-asset column pivoting."]

use std::collections::BTreeMap;

use clams_chart::{AccountKind, NormalBalance};
use clams_ledger::{AssetId, ConnectionId, Instrument, balances::NetBalance};
use clams_reports::{
    AssetMetadata,
    account_balances::{
        AccountAssetRow, AccountBalanceRow, AccountBalancesReport, AccountConnectionRow,
    },
    balance_sheet::BalanceSheetAssetTotals,
    document::Block,
};

use super::BREAKDOWN_NOTE;
use crate::args::report::BtcDisplayUnit;
use crate::report::balance_text::{
    OWN_POSTINGS, asset_balance, asset_label, connection_text, indented, tree,
};
use crate::report::document::table;

#[doc = "Most assets shown side-by-side as columns before switching to per-asset rows."]
const MAX_PIVOT_ASSETS: usize = 4;

#[doc = "Placeholder cell where an account has no postings in that column's asset."]
const EMPTY_CELL: &str = "-";

#[doc = "One rendered balance line carrying its formatted balance per asset ID."]
struct Line {
    label: String,
    values: BTreeMap<AssetId, String>,
}

#[doc = "Appends Assets, Liabilities and Equity sections to `blocks`."]
pub(super) fn append_blocks(
    blocks: &mut Vec<Block>,
    balances: &AccountBalancesReport,
    totals: &[BalanceSheetAssetTotals],
    btc_unit: BtcDisplayUnit,
) {
    if totals.is_empty() {
        return;
    }
    let assets = totals
        .iter()
        .map(BalanceSheetAssetTotals::asset)
        .collect::<Vec<_>>();
    let has_breakdown = balances.accounts().iter().any(|row| {
        matches!(
            row.account().kind(),
            AccountKind::Asset | AccountKind::Liability | AccountKind::Equity
        ) && row
            .assets()
            .iter()
            .any(|asset| !asset.connections().is_empty())
    });
    if has_breakdown {
        blocks.push(Block::Paragraph(BREAKDOWN_NOTE.to_owned()));
    }
    append_standard_section(
        blocks,
        balances,
        totals,
        &assets,
        btc_unit,
        SectionSpec {
            heading: "Assets",
            kind: AccountKind::Asset,
            root_key: "assets",
            empty_message: "No asset balances.",
            total_label: "Total Assets",
            select: BalanceSheetAssetTotals::assets,
            normal: NormalBalance::Debit,
        },
    );
    append_standard_section(
        blocks,
        balances,
        totals,
        &assets,
        btc_unit,
        SectionSpec {
            heading: "Liabilities",
            kind: AccountKind::Liability,
            root_key: "liabilities",
            empty_message: "No liability balances.",
            total_label: "Total Liabilities",
            select: BalanceSheetAssetTotals::liabilities,
            normal: NormalBalance::Credit,
        },
    );
    append_equity_section(blocks, balances, totals, &assets, btc_unit);
}

#[doc = "Parameters for one Assets or Liabilities balance-sheet section."]
#[derive(Clone, Copy)]
struct SectionSpec {
    heading: &'static str,
    kind: AccountKind,
    root_key: &'static str,
    empty_message: &'static str,
    total_label: &'static str,
    select: fn(&BalanceSheetAssetTotals) -> NetBalance,
    normal: NormalBalance,
}

fn append_standard_section(
    blocks: &mut Vec<Block>,
    balances: &AccountBalancesReport,
    totals: &[BalanceSheetAssetTotals],
    assets: &[&AssetMetadata],
    btc_unit: BtcDisplayUnit,
    spec: SectionSpec,
) {
    blocks.push(Block::Heading(spec.heading.to_owned()));
    let mut lines = kind_lines(balances, spec.kind, spec.root_key, btc_unit);
    if lines.is_empty() && totals.iter().all(|total| (spec.select)(total).is_zero()) {
        blocks.push(Block::Paragraph(spec.empty_message.to_owned()));
        return;
    }
    lines.push(total_line(
        spec.total_label,
        totals,
        spec.select,
        spec.normal,
        btc_unit,
    ));
    blocks.push(render_lines(&lines, assets, btc_unit));
}

fn append_equity_section(
    blocks: &mut Vec<Block>,
    balances: &AccountBalancesReport,
    totals: &[BalanceSheetAssetTotals],
    assets: &[&AssetMetadata],
    btc_unit: BtcDisplayUnit,
) {
    blocks.push(Block::Heading("Equity".to_owned()));
    let mut lines = kind_lines(balances, AccountKind::Equity, "equity", btc_unit);
    let has_earnings = totals
        .iter()
        .any(|total| !total.unclosed_earnings().is_zero());
    if has_earnings || lines.is_empty() {
        lines.push(total_line(
            "Unclosed Earnings",
            totals,
            BalanceSheetAssetTotals::unclosed_earnings,
            NormalBalance::Credit,
            btc_unit,
        ));
    }
    lines.push(total_line(
        "Total Equity",
        totals,
        BalanceSheetAssetTotals::total_equity,
        NormalBalance::Credit,
        btc_unit,
    ));
    lines.push(total_line(
        "Total Liabilities & Equity",
        totals,
        BalanceSheetAssetTotals::total_liabilities_and_equity,
        NormalBalance::Credit,
        btc_unit,
    ));
    blocks.push(render_lines(&lines, assets, btc_unit));
}

fn kind_lines(
    balances: &AccountBalancesReport,
    kind: AccountKind,
    root_key: &str,
    btc_unit: BtcDisplayUnit,
) -> Vec<Line> {
    let matching = balances
        .accounts()
        .iter()
        .filter(|row| row.account().kind() == kind && !row.assets().is_empty())
        .cloned()
        .collect::<Vec<_>>();
    let ordered = tree(&matching);
    let root_id = matching
        .iter()
        .find(|row| row.account().parent_id().is_none() && row.account().key().as_str() == root_key)
        .map(|row| row.account().id());
    let mut lines = Vec::new();
    for (row, depth) in ordered {
        let is_standard_root = root_id.is_some_and(|id| id == row.account().id());
        if is_standard_root {
            append_direct_root_lines(&mut lines, row, btc_unit);
            continue;
        }
        let adjusted_depth = if root_id.is_some() && depth > 0 {
            depth.saturating_sub(1)
        } else {
            depth
        };
        append_account_lines(&mut lines, row, adjusted_depth, btc_unit);
    }
    lines
}

fn append_direct_root_lines(
    lines: &mut Vec<Line>,
    row: &AccountBalanceRow,
    btc_unit: BtcDisplayUnit,
) {
    let normal = row.account().normal_balance();
    let direct_values = row
        .assets()
        .iter()
        .filter_map(|asset| {
            let direct = asset.direct()?;
            Some((
                asset.asset().id(),
                asset_balance(direct.observed_net(), normal, asset.asset(), btc_unit),
            ))
        })
        .collect::<BTreeMap<_, _>>();
    if !direct_values.is_empty() {
        lines.push(Line {
            label: OWN_POSTINGS.to_owned(),
            values: direct_values,
        });
    }
    append_connection_lines(lines, row.assets(), normal, 1, btc_unit);
}

fn append_account_lines(
    lines: &mut Vec<Line>,
    row: &AccountBalanceRow,
    depth: usize,
    btc_unit: BtcDisplayUnit,
) {
    let normal = row.account().normal_balance();
    let subtree_values = row
        .assets()
        .iter()
        .map(|asset| {
            (
                asset.asset().id(),
                asset_balance(
                    asset.subtree().observed_net(),
                    normal,
                    asset.asset(),
                    btc_unit,
                ),
            )
        })
        .collect::<BTreeMap<_, _>>();
    lines.push(Line {
        label: indented(row.account().label().as_str(), depth),
        values: subtree_values,
    });
    let child_depth = depth.saturating_add(1);
    let own_values = row
        .assets()
        .iter()
        .filter_map(|asset| {
            let direct = asset.direct().filter(|direct| *direct != asset.subtree())?;
            Some((
                asset.asset().id(),
                asset_balance(direct.observed_net(), normal, asset.asset(), btc_unit),
            ))
        })
        .collect::<BTreeMap<_, _>>();
    if !own_values.is_empty() {
        lines.push(Line {
            label: indented(OWN_POSTINGS, child_depth),
            values: own_values,
        });
    }
    append_connection_lines(lines, row.assets(), normal, child_depth, btc_unit);
}

fn append_connection_lines(
    lines: &mut Vec<Line>,
    asset_rows: &[AccountAssetRow],
    normal: NormalBalance,
    depth: usize,
    btc_unit: BtcDisplayUnit,
) {
    type BreakdownKey = (ConnectionId, Option<Instrument>);
    let mut grouped = BTreeMap::<BreakdownKey, (String, BTreeMap<AssetId, String>)>::new();
    for asset_row in asset_rows {
        for connection in asset_row.connections() {
            let key = (
                connection.connection().id(),
                connection.instrument().copied(),
            );
            let entry = grouped
                .entry(key)
                .or_insert_with(|| (breakdown_label(connection, depth), BTreeMap::new()));
            entry.1.insert(
                asset_row.asset().id(),
                asset_balance(
                    connection.quantities().observed_net(),
                    normal,
                    asset_row.asset(),
                    btc_unit,
                ),
            );
        }
    }
    for (_, (label, values)) in grouped {
        lines.push(Line { label, values });
    }
}

fn breakdown_label(connection: &AccountConnectionRow, depth: usize) -> String {
    indented(&connection_text(connection), depth)
}

fn total_line(
    label: &str,
    totals: &[BalanceSheetAssetTotals],
    select: fn(&BalanceSheetAssetTotals) -> NetBalance,
    normal: NormalBalance,
    btc_unit: BtcDisplayUnit,
) -> Line {
    let values = totals
        .iter()
        .map(|total| {
            (
                total.asset().id(),
                asset_balance(select(total), normal, total.asset(), btc_unit),
            )
        })
        .collect();
    Line {
        label: label.to_owned(),
        values,
    }
}

fn render_lines(lines: &[Line], assets: &[&AssetMetadata], btc_unit: BtcDisplayUnit) -> Block {
    if assets.len() <= MAX_PIVOT_ASSETS {
        render_pivoted(lines, assets, btc_unit)
    } else {
        render_by_asset(lines, assets, btc_unit)
    }
}

fn render_pivoted(lines: &[Line], assets: &[&AssetMetadata], btc_unit: BtcDisplayUnit) -> Block {
    let asset_headings = assets
        .iter()
        .map(|asset| asset_label(asset, btc_unit))
        .collect::<Vec<_>>();
    let mut headings = Vec::with_capacity(1_usize.saturating_add(asset_headings.len()));
    headings.push("Account");
    headings.extend(asset_headings.iter().map(String::as_str));
    let rows = lines
        .iter()
        .map(|line| {
            let mut cells = Vec::with_capacity(headings.len());
            cells.push(line.label.clone());
            for asset in assets {
                cells.push(
                    line.values
                        .get(&asset.id())
                        .cloned()
                        .unwrap_or_else(|| EMPTY_CELL.to_owned()),
                );
            }
            cells
        })
        .collect();
    table(&headings, rows)
}

fn render_by_asset(lines: &[Line], assets: &[&AssetMetadata], btc_unit: BtcDisplayUnit) -> Block {
    let mut rows = Vec::new();
    for asset in assets {
        let label = asset_label(asset, btc_unit);
        for line in lines {
            if let Some(value) = line.values.get(&asset.id()) {
                rows.push(vec![line.label.clone(), label.clone(), value.clone()]);
            }
        }
    }
    table(&["Account", "Asset", "Balance"], rows)
}
