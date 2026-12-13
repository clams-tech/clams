#![doc = "Renders balance-sheet statement lines as pivoted asset columns or vertical asset rows with optional home-currency totals."]

use clams_reports::{AssetMetadata, document::Block};

use super::Line;
use crate::args::report::BtcDisplayUnit;
use crate::report::balance_sheet_document::summary::HomeValuation;
use crate::report::balance_text::asset_label;
use crate::report::document::table;
use crate::storage::CliResult;

#[doc = "Most assets shown side-by-side as columns before switching to per-asset rows."]
const MAX_PIVOT_ASSETS: usize = 4;

#[doc = "Placeholder cell where an account has no postings in that column's asset."]
const EMPTY_CELL: &str = "-";

pub(super) fn render_lines(
    lines: &[Line],
    assets: &[&AssetMetadata],
    btc_unit: BtcDisplayUnit,
    home: Option<&mut HomeValuation<'_>>,
) -> CliResult<Block> {
    if assets.len() <= MAX_PIVOT_ASSETS {
        render_pivoted(lines, assets, btc_unit, home)
    } else {
        render_by_asset(lines, assets, btc_unit, home)
    }
}

fn render_pivoted(
    lines: &[Line],
    assets: &[&AssetMetadata],
    btc_unit: BtcDisplayUnit,
    mut home: Option<&mut HomeValuation<'_>>,
) -> CliResult<Block> {
    let mut headings = Vec::with_capacity(assets.len().saturating_add(2));
    headings.push("Account".to_owned());
    headings.extend(assets.iter().map(|asset| asset_label(asset, btc_unit)));
    if let Some(col) = home.as_ref() {
        headings.push(format!("Total ({})", col.fiat.as_str()));
    }
    let heading_refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    let mut rows = Vec::with_capacity(lines.len());
    for line in lines {
        let mut cells = Vec::with_capacity(headings.len());
        cells.push(line.label.clone());
        let mut items = Vec::with_capacity(assets.len());
        for asset in assets {
            if let Some((text, signed)) = line.values.get(&asset.id()) {
                cells.push(text.clone());
                items.push((Some(asset.code()), *signed));
            } else {
                cells.push(EMPTY_CELL.to_owned());
            }
        }
        if let Some(col) = home.as_mut() {
            cells.push(col.cell(&items)?);
        }
        rows.push(cells);
    }
    Ok(table(&heading_refs, rows))
}

fn render_by_asset(
    lines: &[Line],
    assets: &[&AssetMetadata],
    btc_unit: BtcDisplayUnit,
    mut home: Option<&mut HomeValuation<'_>>,
) -> CliResult<Block> {
    let mut headings = vec![
        "Account".to_owned(),
        "Asset".to_owned(),
        "Balance".to_owned(),
    ];
    if let Some(col) = home.as_ref() {
        headings.push(format!("Value ({})", col.fiat.as_str()));
    }
    let heading_refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    let mut rows = Vec::new();
    for asset in assets {
        let label = asset_label(asset, btc_unit);
        for line in lines {
            if let Some((value, signed)) = line.values.get(&asset.id()) {
                let mut cells = vec![line.label.clone(), label.clone(), value.clone()];
                if let Some(col) = home.as_mut() {
                    cells.push(col.single_cell(asset.code(), *signed)?);
                }
                rows.push(cells);
            }
        }
    }
    Ok(table(&heading_refs, rows))
}
