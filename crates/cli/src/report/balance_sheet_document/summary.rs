#![doc = "Balance-sheet Summary table with per-currency native columns, home-currency conversions, and strict normalized totals."]

use clams_chart::NormalBalance;
use clams_engine::EngineRead;
use clams_ledger::{Decimal, Timestamp, balances::NetBalance};
use clams_rates::FiatCode;
use clams_reports::{balance_sheet::BalanceSheetAssetTotals, document::Block};

use super::{BalanceSheetDisplay, BalanceSheetMode};
use crate::report::balance_text::{asset_balance, asset_label};
use crate::report::document::table;
use crate::report::fiat::{self, FiatPricer, signed_net};
use crate::storage::CliResult;

#[doc = "Shared inputs for computing a home-currency valuation column across balance-sheet tables."]
pub(super) struct HomeValuation<'a> {
    pub(super) read: &'a EngineRead<'a>,
    pub(super) pricer: &'a mut FiatPricer,
    pub(super) fiat: &'a FiatCode,
    pub(super) as_of: Timestamp,
}

impl HomeValuation<'_> {
    #[doc = "Values a list of `(asset_code, signed_amount)` items into the home currency as one table cell."]
    pub(super) fn cell(&mut self, items: &[(Option<&str>, Decimal)]) -> CliResult<String> {
        let valued = self
            .pricer
            .value_items_for(self.read, self.fiat, self.as_of, items, None)?;
        fiat::format_cell(&valued)
    }

    #[doc = "Values one `(asset_code, signed_amount)` quantity into the home currency as one table cell."]
    pub(super) fn single_cell(&mut self, code: &str, amount: Decimal) -> CliResult<String> {
        match self
            .pricer
            .value_asset(self.read, self.fiat, self.as_of, Some(code), amount, None)?
        {
            Some(valued) => fiat::format_cell(&valued),
            None => Ok("unpriced (unpriced_asset)".to_owned()),
        }
    }
}

#[doc = "Builds the Summary table (and optional rate-sync note) with per-currency native balances and normalized home-currency totals."]
pub(super) fn summary_blocks(
    totals: &[BalanceSheetAssetTotals],
    display: BalanceSheetDisplay,
    mut home: Option<HomeValuation<'_>>,
) -> CliResult<Vec<Block>> {
    if totals.is_empty() {
        return Ok(vec![Block::Paragraph("No asset has a balance.".to_owned())]);
    }
    let show_residual = totals.iter().any(|total| !total.residual().is_zero());
    let home_code = home.as_ref().map(|col| col.fiat.as_str().to_owned());
    let headings = summary_headings(display.mode, home_code.as_deref(), show_residual);
    let heading_refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    let mut rows = totals
        .iter()
        .map(|total| summary_row(total, display, show_residual, home.as_mut()))
        .collect::<CliResult<Vec<_>>>()?;
    let mut sync_note = None;
    if let Some(col) = home.as_mut() {
        let (total_row, next_cmd) = home_total_row(totals, display.mode, show_residual, col)?;
        rows.push(total_row);
        if let Some(cmd) = next_cmd {
            sync_note = Some(format!(
                "Note: some {} valuations are unpriced; run `{cmd}` to refresh rates.",
                col.fiat.as_str()
            ));
        }
    }
    let mut blocks = vec![table(&heading_refs, rows)];
    if let Some(note) = sync_note {
        blocks.push(Block::Paragraph(note));
    }
    Ok(blocks)
}

fn summary_headings(
    mode: BalanceSheetMode,
    home_code: Option<&str>,
    show_residual: bool,
) -> Vec<String> {
    let mut headings = match mode {
        BalanceSheetMode::Standard => vec![
            "Asset".to_owned(),
            "Assets".to_owned(),
            "Liabilities".to_owned(),
            "Total Equity".to_owned(),
        ],
        BalanceSheetMode::Detail => vec![
            "Asset".to_owned(),
            "Assets".to_owned(),
            "Liabilities".to_owned(),
            "Equity".to_owned(),
            "Unclosed earnings".to_owned(),
            "Total Equity".to_owned(),
        ],
    };
    if let Some(code) = home_code {
        headings.push(format!("Assets ({code})"));
        headings.push(format!("Liabilities ({code})"));
        headings.push(format!("Total Equity ({code})"));
    }
    if show_residual {
        headings.push("Residual".to_owned());
    }
    headings
}

fn summary_row(
    total: &BalanceSheetAssetTotals,
    display: BalanceSheetDisplay,
    show_residual: bool,
    home: Option<&mut HomeValuation<'_>>,
) -> CliResult<Vec<String>> {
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
    if let Some(col) = home {
        let code = asset.code();
        cells.push(col.single_cell(code, signed_net(total.assets(), NormalBalance::Debit)?)?);
        cells.push(col.single_cell(
            code,
            signed_net(total.liabilities(), NormalBalance::Credit)?,
        )?);
        cells.push(col.single_cell(
            code,
            signed_net(total.total_equity(), NormalBalance::Credit)?,
        )?);
    }
    if show_residual {
        cells.push(asset_balance(
            total.residual(),
            NormalBalance::Debit,
            asset,
            unit,
        ));
    }
    Ok(cells)
}

fn home_total_row(
    totals: &[BalanceSheetAssetTotals],
    mode: BalanceSheetMode,
    show_residual: bool,
    col: &mut HomeValuation<'_>,
) -> CliResult<(Vec<String>, Option<String>)> {
    let collect = |pick: fn(&BalanceSheetAssetTotals) -> NetBalance, normal: NormalBalance| {
        totals
            .iter()
            .map(|total| Ok((Some(total.asset().code()), signed_net(pick(total), normal)?)))
            .collect::<CliResult<Vec<_>>>()
    };
    let assets_val = col.pricer.value_items_for(
        col.read,
        col.fiat,
        col.as_of,
        &collect(BalanceSheetAssetTotals::assets, NormalBalance::Debit)?,
        None,
    )?;
    let liab_val = col.pricer.value_items_for(
        col.read,
        col.fiat,
        col.as_of,
        &collect(BalanceSheetAssetTotals::liabilities, NormalBalance::Credit)?,
        None,
    )?;
    let equity_val = col.pricer.value_items_for(
        col.read,
        col.fiat,
        col.as_of,
        &collect(BalanceSheetAssetTotals::total_equity, NormalBalance::Credit)?,
        None,
    )?;
    let next_cmd = fiat::merge_sync_commands(&[
        assets_val.next_command.as_deref(),
        liab_val.next_command.as_deref(),
        equity_val.next_command.as_deref(),
    ]);
    let native_blanks: usize = match mode {
        BalanceSheetMode::Standard => 3,
        BalanceSheetMode::Detail => 5,
    };
    let mut cells = Vec::with_capacity(native_blanks.saturating_add(5));
    cells.push(format!("Total ({})", col.fiat.as_str()));
    for _ in 0..native_blanks {
        cells.push(String::new());
    }
    cells.push(fiat::format_cell(&assets_val)?);
    cells.push(fiat::format_cell(&liab_val)?);
    cells.push(fiat::format_cell(&equity_val)?);
    if show_residual {
        cells.push(String::new());
    }
    Ok((cells, next_cmd))
}
