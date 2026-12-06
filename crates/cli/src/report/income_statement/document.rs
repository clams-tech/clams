#![doc = "Human, PDF and CSV presentation of standalone income statements."]

use std::collections::BTreeMap;

use clams_chart::ChartOfAccounts;
use clams_ledger::{AccountId, Amount, AssetId, Decimal};
use clams_rates::FiatCode;
use clams_reports::{
    AssetMetadata,
    document::{Block, Section},
};

use super::{AccountTotals, FiatBucket, IncomeStatementData, NetworkStatement, StatementTotals};
use crate::args::report::BtcDisplayUnit;
use crate::display::{decimal_text, zoned};
use crate::report::balance_text::asset_amount;
use crate::report::document::{fields, section, table};
use crate::report::fiat::format_signed_fiat;
use crate::storage::CliResult;

pub(super) const TITLE: &str = "Income statement";

pub(super) fn sections(
    data: &IncomeStatementData,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Section>> {
    let mut header = Vec::new();
    if let Some(from) = data.from {
        header.push(("From (inclusive)", zoned(from, data.timezone)));
    }
    if let Some(to) = data.to {
        header.push(("To (exclusive)", zoned(to, data.timezone)));
    }
    if let Some(interval) = data.interval {
        header.push(("Interval", interval.to_owned()));
        header.push(("Timezone", data.timezone.to_string()));
    }
    if !data.fiats.is_empty() {
        header.push((
            "Fiat",
            data.fiats
                .iter()
                .map(FiatCode::as_str)
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    header.push(("Scanned journals", data.scanned_journals.to_string()));
    let mut out = vec![section("Parameters", vec![fields(header)])];
    if data.networks.is_empty() {
        out.push(section(
            "Statement",
            vec![Block::Paragraph(
                "No income or expense postings matched the selected filters.".to_owned(),
            )],
        ));
        return Ok(out);
    }
    for network in &data.networks {
        out.push(network_section(network, data, btc_unit)?);
    }
    Ok(out)
}

fn network_section(
    network: &NetworkStatement,
    data: &IncomeStatementData,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Section> {
    let mut blocks = Vec::new();
    if !data.fiats.is_empty() {
        blocks.push(Block::Heading("Fiat summary".to_owned()));
        blocks.push(fiat_summary_table(&network.totals, &data.fiats)?);
    }
    blocks.push(Block::Heading("Income".to_owned()));
    blocks.push(accounts_block(
        &network.totals.income,
        "No income in this period.",
        &data.chart,
        &data.assets,
        &data.fiats,
        btc_unit,
    )?);
    blocks.push(Block::Heading("Expenses".to_owned()));
    blocks.push(accounts_block(
        &network.totals.expenses,
        "No expenses in this period.",
        &data.chart,
        &data.assets,
        &data.fiats,
        btc_unit,
    )?);
    blocks.push(Block::Heading("Net income by asset".to_owned()));
    blocks.push(native_summary_table(
        &network.totals,
        &data.assets,
        btc_unit,
    )?);
    if !network.periods.is_empty() {
        blocks.push(Block::Heading("Periods".to_owned()));
        blocks.push(periods_table(network, data, btc_unit)?);
    }
    Ok(section(format!("Network: {}", network.network), blocks))
}

fn fiat_summary_table(totals: &StatementTotals, fiats: &[FiatCode]) -> CliResult<Block> {
    let mut rows = Vec::with_capacity(fiats.len());
    for fiat in fiats {
        let code = fiat.as_str();
        let inc = totals
            .total_income_fiat
            .get(code)
            .cloned()
            .unwrap_or_default();
        let exp = totals
            .total_expenses_fiat
            .get(code)
            .cloned()
            .unwrap_or_default();
        let net = inc
            .total
            .checked_sub(exp.total)
            .ok_or("net income fiat overflow")?;
        let unpriced = inc.unpriced_postings.saturating_add(exp.unpriced_postings);
        let status = if unpriced == 0 {
            "complete"
        } else if inc.priced_postings.saturating_add(exp.priced_postings) > 0 {
            "partial"
        } else {
            "unpriced"
        };
        rows.push(vec![
            code.to_owned(),
            fiat_cell(inc.total, code)?,
            fiat_cell(exp.total, code)?,
            fiat_cell(net, code)?,
            status.to_owned(),
        ]);
    }
    Ok(table(
        &["Fiat", "Income", "Expenses", "Net income", "Status"],
        rows,
    ))
}

fn accounts_block(
    accounts: &BTreeMap<AccountId, AccountTotals>,
    empty_note: &str,
    chart: &ChartOfAccounts,
    assets: &BTreeMap<AssetId, AssetMetadata>,
    fiats: &[FiatCode],
    btc_unit: BtcDisplayUnit,
) -> CliResult<Block> {
    if accounts.is_empty() {
        return Ok(Block::Paragraph(empty_note.to_owned()));
    }
    let mut headings = vec![
        "Account".to_owned(),
        "Key".to_owned(),
        "Native amount".to_owned(),
    ];
    for fiat in fiats {
        headings.push(fiat.as_str().to_owned());
    }
    headings.push("Postings".to_owned());
    let mut rows = Vec::with_capacity(accounts.len());
    for (id, totals) in accounts {
        let (label, key) = chart.get(*id).map_or_else(
            || (id.to_string(), id.to_string()),
            |acct| {
                (
                    acct.label().as_str().to_owned(),
                    acct.key().as_str().to_owned(),
                )
            },
        );
        let native = format_native_map(&totals.native_by_asset, assets, btc_unit)?;
        let mut row = vec![label, key, native];
        for fiat in fiats {
            let bucket = totals.fiat.get(fiat.as_str()).cloned().unwrap_or_default();
            row.push(bucket_cell(&bucket, fiat.as_str())?);
        }
        row.push(totals.posting_count.to_string());
        rows.push(row);
    }
    let refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    Ok(table(&refs, rows))
}

fn native_summary_table(
    totals: &StatementTotals,
    assets: &BTreeMap<AssetId, AssetMetadata>,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Block> {
    let mut ids: Vec<AssetId> = totals
        .total_income_native
        .keys()
        .chain(totals.total_expenses_native.keys())
        .copied()
        .collect();
    ids.sort();
    ids.dedup();
    let mut rows = Vec::with_capacity(ids.len());
    for id in ids {
        let inc = totals
            .total_income_native
            .get(&id)
            .copied()
            .unwrap_or(Decimal::ZERO);
        let exp = totals
            .total_expenses_native
            .get(&id)
            .copied()
            .unwrap_or(Decimal::ZERO);
        let net = inc.checked_sub(exp).ok_or("native net income overflow")?;
        let label = assets
            .get(&id)
            .map_or_else(|| id.to_string(), |a| a.code().to_owned());
        rows.push(vec![
            label,
            format_signed_asset(assets.get(&id), inc, btc_unit)?,
            format_signed_asset(assets.get(&id), exp, btc_unit)?,
            format_signed_asset(assets.get(&id), net, btc_unit)?,
        ]);
    }
    Ok(table(&["Asset", "Income", "Expenses", "Net income"], rows))
}

fn periods_table(
    network: &NetworkStatement,
    data: &IncomeStatementData,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Block> {
    let mut headings = vec!["From".to_owned(), "To".to_owned()];
    if data.fiats.is_empty() {
        headings.extend(["Income".to_owned(), "Expenses".to_owned()]);
    } else {
        for fiat in &data.fiats {
            let code = fiat.as_str();
            headings.push(format!("Income ({code})"));
            headings.push(format!("Expenses ({code})"));
            headings.push(format!("Net ({code})"));
        }
    }
    let mut rows = Vec::with_capacity(network.periods.len());
    for period in &network.periods {
        let mut row = vec![
            zoned(period.from, data.timezone),
            zoned(period.to, data.timezone),
        ];
        if data.fiats.is_empty() {
            row.push(format_native_map(
                &period.totals.total_income_native,
                &data.assets,
                btc_unit,
            )?);
            row.push(format_native_map(
                &period.totals.total_expenses_native,
                &data.assets,
                btc_unit,
            )?);
        } else {
            for fiat in &data.fiats {
                let code = fiat.as_str();
                let inc = period
                    .totals
                    .total_income_fiat
                    .get(code)
                    .cloned()
                    .unwrap_or_default();
                let exp = period
                    .totals
                    .total_expenses_fiat
                    .get(code)
                    .cloned()
                    .unwrap_or_default();
                let net = inc
                    .total
                    .checked_sub(exp.total)
                    .ok_or("period net income overflow")?;
                row.push(bucket_cell(&inc, code)?);
                row.push(bucket_cell(&exp, code)?);
                row.push(fiat_cell(net, code)?);
            }
        }
        rows.push(row);
    }
    let refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    Ok(table(&refs, rows))
}

fn format_native_map(
    map: &BTreeMap<AssetId, Decimal>,
    assets: &BTreeMap<AssetId, AssetMetadata>,
    btc_unit: BtcDisplayUnit,
) -> CliResult<String> {
    if map.is_empty() {
        return Ok("0".to_owned());
    }
    let mut parts = Vec::with_capacity(map.len());
    for (id, value) in map {
        parts.push(format_signed_asset(assets.get(id), *value, btc_unit)?);
    }
    Ok(parts.join(", "))
}

fn format_signed_asset(
    asset: Option<&AssetMetadata>,
    value: Decimal,
    btc_unit: BtcDisplayUnit,
) -> CliResult<String> {
    let sign = if value.is_sign_negative() && !value.is_zero() {
        "-"
    } else {
        ""
    };
    if let Some(meta) = asset {
        let abs = Amount::new(value.abs(), meta.precision())?;
        Ok(format!("{sign}{}", asset_amount(abs, meta, btc_unit)))
    } else {
        Ok(format!("{sign}{}", decimal_text(&value.abs().to_string())))
    }
}

fn fiat_cell(value: Decimal, code: &str) -> CliResult<String> {
    let raw = format_signed_fiat(value)?;
    Ok(format!("{} {code}", decimal_text(&raw)))
}

fn bucket_cell(bucket: &FiatBucket, code: &str) -> CliResult<String> {
    let base = fiat_cell(bucket.total, code)?;
    if bucket.unpriced_postings > 0 {
        Ok(format!("{base} ({})", bucket.status()))
    } else {
        Ok(base)
    }
}
