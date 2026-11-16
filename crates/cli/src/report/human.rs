#![doc = r" Human-readable report rendering."]

use std::fmt::Write as _;

use clams_engine::balance_sheet::BalanceSheetReceipt;
use clams_ledger::balances::{BalanceOrigin, NetBalance};
use clams_reports::{
    AssetMetadata,
    account_balances::{
        AccountAssetRow, AccountBalancesReport, AccountConnectionRow, BalanceQuantities,
    },
    balance_sheet::BalanceSheetReport,
};

use crate::report::evidence::evidence_text;
use crate::storage::CliResult;

use super::{account_kind, balance_status, journal_coverage, normal_balance};

pub(super) fn receipt(
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
) -> CliResult<String> {
    let mut output = String::new();
    for section in &receipt.networks {
        writeln!(&mut output, "Network: {}", section.network)?;
        header(&mut output, receipt, assets, &section.report)?;
        totals(&mut output, &section.report)?;
        accounts(&mut output, section.report.account_balances())?;
    }
    evidence(&mut output, receipt)?;
    Ok(output.trim_end().to_owned())
}

fn header(
    output: &mut String,
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
    report: &BalanceSheetReport,
) -> CliResult<()> {
    let balances = report.account_balances();
    writeln!(output, "Balance sheet")?;
    writeln!(
        output,
        "Cutoff: {} (inclusive)",
        balances.as_of().to_rfc3339()
    )?;
    writeln!(output, "Status: {}", balance_status(balances.status()))?;
    writeln!(
        output,
        "Coverage: {}",
        journal_coverage(balances.coverage())
    )?;
    writeln!(output, "Origin: {}", origin_text(balances.origin()))?;
    for (index, asset) in assets.iter().enumerate() {
        let chart = if index == 0 { "persisted chart; " } else { "" };
        writeln!(
            output,
            "Selection: {chart}asset {} ({}, {}, precision {})",
            asset.id(),
            asset.code(),
            asset.unit(),
            asset.precision(),
        )?;
    }
    writeln!(output, "Excluded journals: {}", receipt.excluded_journals)?;
    Ok(())
}

fn accounts(output: &mut String, balances: &AccountBalancesReport) -> CliResult<()> {
    writeln!(output)?;
    writeln!(output, "Accounts")?;
    writeln!(
        output,
        "Direct and subtree are overlapping views; do not add them together."
    )?;
    for row in balances.accounts() {
        let account = row.account();
        writeln!(
            output,
            "{}  {}  kind={} normal={}",
            account.key(),
            account.label(),
            account_kind(account.kind()),
            normal_balance(account.normal_balance()),
        )?;
        if row.assets().is_empty() {
            writeln!(output, "  no observed asset rows")?;
        }
        for asset in row.assets() {
            account_asset(output, asset)?;
        }
    }
    Ok(())
}

fn instrument_text(row: &AccountConnectionRow) -> String {
    let Some(instrument) = row.instrument() else {
        return String::new();
    };
    let reference = instrument.reference();
    let reference = if reference.is_empty() {
        String::new()
    } else {
        format!(" {reference}")
    };
    let label = row
        .instrument_label()
        .map(|label| format!(" ({label})"))
        .unwrap_or_default();
    format!(
        " instrument {}{reference}{label}",
        instrument.kind().as_str()
    )
}

#[doc = "A connection or instrument row's identity: its connection, deleted mark and instrument."]
pub(super) fn connection_text(row: &AccountConnectionRow) -> String {
    format!(
        "connection {} ({}){}{}",
        row.connection().id(),
        row.connection().label(),
        if row.connection().is_deleted() {
            " [deleted]"
        } else {
            ""
        },
        instrument_text(row),
    )
}

fn account_asset(output: &mut String, asset: &AccountAssetRow) -> CliResult<()> {
    writeln!(
        output,
        "  {} ({}, precision {}):",
        asset.asset().code(),
        asset.asset().unit(),
        asset.asset().precision(),
    )?;
    match asset.direct() {
        Some(direct) => quantities(output, "direct", direct)?,
        None => writeln!(output, "    direct: absent")?,
    }
    quantities(output, "subtree", asset.subtree())?;
    if !asset.connections().is_empty() {
        writeln!(
            output,
            "    connection and instrument rows are direct alternatives; they overlap direct totals and are separate from subtree totals."
        )?;
        for connection in asset.connections() {
            writeln!(output, "    {}:", connection_text(connection))?;
            let view = if connection.instrument().is_some() {
                "instrument"
            } else {
                "connection"
            };
            quantities(output, view, connection.quantities())?;
        }
    }
    Ok(())
}

fn totals(output: &mut String, report: &BalanceSheetReport) -> CliResult<()> {
    writeln!(output)?;
    writeln!(output, "Totals")?;
    if report.totals().is_empty() {
        writeln!(output, "No observed asset totals.")?;
    }
    for total in report.totals() {
        writeln!(
            output,
            "{} ({}): assets {}; liabilities {}; equity {}; unclosed earnings {}; residual {}",
            total.asset().code(),
            total.asset().unit(),
            net(total.assets()),
            net(total.liabilities()),
            net(total.equity()),
            net(total.unclosed_earnings()),
            net(total.residual()),
        )?;
    }
    Ok(())
}

fn evidence(output: &mut String, receipt: &BalanceSheetReceipt) -> CliResult<()> {
    writeln!(output)?;
    writeln!(
        output,
        "Issues (retained {}, declared {})",
        receipt.issues.len(),
        receipt.generation.issue_count,
    )?;
    for issue in &receipt.issues {
        writeln!(
            output,
            "  id={} kind={} evidence={}",
            serde_json::to_string(&issue.id)?,
            serde_json::to_string(&issue.kind)?,
            evidence_text(&issue.bytes)?,
        )?;
    }
    if !receipt.issue_evidence_complete {
        writeln!(
            output,
            "Detailed evidence is incomplete; retained and declared counts differ."
        )?;
    }
    Ok(())
}

fn quantities(
    output: &mut String,
    label: &str,
    values: BalanceQuantities,
) -> Result<(), std::fmt::Error> {
    writeln!(
        output,
        "    {label}: movement debit {} credit {}; opening {}; observed {}",
        values.movement_debits(),
        values.movement_credits(),
        values.opening().map_or_else(|| "unknown".to_owned(), net),
        net(values.observed_net()),
    )
}

pub(super) fn net(value: NetBalance) -> String {
    match value.side() {
        Some(side) => format!("{} {}", side.as_str(), value.amount()),
        None => format!("none {}", value.amount()),
    }
}

pub(super) fn origin_text(origin: &BalanceOrigin) -> String {
    match origin {
        BalanceOrigin::Inception => "inception (explicit known-zero opening)".to_owned(),
        BalanceOrigin::Opening { reference, as_of } => {
            format!("opening snapshot {reference} at {}", as_of.to_rfc3339())
        }
        BalanceOrigin::Unknown => "unknown opening position".to_owned(),
    }
}
