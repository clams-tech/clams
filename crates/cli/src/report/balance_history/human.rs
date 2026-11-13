#![doc = "Bounded tables of observed and available closing positions at every network cutoff."]

use std::io::Write as _;

use clams_engine::balance_history::{BalanceHistoryReceipt, BalanceHistoryRequest};
use clams_reports::{account_balances::BalanceQuantities, balance_history::BalanceHistorySample};

use crate::{
    report::{
        bounded::{BoundedOutput, MAX_CLI_OUTPUT_BYTES},
        human::{net, origin_text},
        journal_coverage,
    },
    storage::CliResult,
    table,
};

pub(super) fn render(
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
) -> CliResult<String> {
    let mut output = BoundedOutput::new(MAX_CLI_OUTPUT_BYTES);
    let written = write(&mut output, receipt, request);
    let text = output.finish().map_err(crate::failure::context("balance history output is too large; reduce the range, use a coarser interval or select an account subtree"))?;
    written?;
    Ok(text.trim_end().to_owned())
}

fn write(
    output: &mut BoundedOutput,
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
) -> CliResult<()> {
    writeln!(
        output,
        "Balance history; interval {}; timezone {}",
        request.interval.as_str(),
        crate::report::history::timezone_text(request.timezone)
    )?;
    writeln!(
        output,
        "Direct and subtree are overlapping views; do not add them together."
    )?;
    for network in &receipt.networks {
        writeln!(output, "Network: {}", network.network)?;
        for sample in &network.samples {
            writeln!(
                output,
                "Cutoff: {} (inclusive); Status: {}; Coverage: {}; Origin: {}",
                sample.as_of().to_rfc3339(),
                sample.status().as_str(),
                journal_coverage(sample.coverage()),
                origin_text(sample.origin())
            )?;
            let rows = rows(sample);
            writeln!(
                output,
                "{}",
                table::render(
                    &[
                        "Account",
                        "Asset/unit",
                        "View",
                        "Movement debit",
                        "Movement credit",
                        "Opening",
                        "Observed",
                        "Closing"
                    ],
                    &rows
                )
            )?;
        }
    }
    writeln!(
        output,
        "Source journals: {}; excluded: {}",
        receipt.scanned_journals, receipt.excluded_journals
    )?;
    writeln!(
        output,
        "Issues: retained {}; declared {}; evidence complete: {}",
        receipt.issues.len(),
        receipt.generation.issue_count,
        receipt.issue_evidence_complete
    )?;
    for issue in &receipt.issues {
        writeln!(
            output,
            "  id={} kind={} evidence={}",
            serde_json::to_string(&issue.id)?,
            serde_json::to_string(&issue.kind)?,
            crate::report::evidence::evidence_text(&issue.bytes)?
        )?;
    }
    Ok(())
}

fn rows(sample: &BalanceHistorySample) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    for account in sample.accounts() {
        let label = format!("{} {}", account.account().key(), account.account().label());
        if account.assets().is_empty() {
            rows.push(vec![
                label,
                String::new(),
                "no observed asset rows".to_owned(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ]);
            continue;
        }
        for asset in account.assets() {
            let unit = format!("{} / {}", asset.asset().code(), asset.asset().unit());
            for (view, quantities) in [
                ("direct", asset.direct()),
                ("subtree", Some(asset.subtree())),
            ] {
                if let Some(quantities) = quantities {
                    rows.push(quantity_row(&label, &unit, view, quantities, sample));
                }
            }
        }
    }
    rows
}

fn quantity_row(
    account: &str,
    unit: &str,
    view: &str,
    quantity: BalanceQuantities,
    sample: &BalanceHistorySample,
) -> Vec<String> {
    vec![
        account.to_owned(),
        unit.to_owned(),
        view.to_owned(),
        quantity.movement_debits().to_string(),
        quantity.movement_credits().to_string(),
        quantity.opening().map_or_else(|| "unknown".to_owned(), net),
        net(quantity.observed_net()),
        sample.closing_accounts().map_or_else(
            || "unavailable".to_owned(),
            |_| net(quantity.observed_net()),
        ),
    ]
}
