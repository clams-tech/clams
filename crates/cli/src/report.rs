#![doc = r" The report command: balance sheets and histories, holdings, journal entries and realized gains."]

mod balance_history;
mod balance_sheet_csv;
mod balance_sheet_document;
mod balance_sheet_json;
mod balance_text;
mod bounded;
mod catalogue;
pub(crate) mod consolidate;
mod document;
mod export;
pub(crate) mod fiat;
mod flows;
pub(crate) mod gains_policy;
mod history;
mod holdings;
mod income_statement;
pub(crate) mod journal_entries;
mod lightning_pnl;
mod lots;
mod output_file;
mod pagination;
mod portfolio_history;
mod postings;
mod realized_gains;

use clams_chart::{AccountKind, NormalBalance, Provenance};
use clams_engine::CancellationToken;
use clams_engine::api::journal::JournalReadLimits;
use clams_ledger::balances::{BalanceBasis, BalanceStatus, JournalCoverage};
use clams_reports::account_balances::{AccountBalanceOptions, ConnectionBreakdown};
use serde_json::Value;

use crate::{
    args::report::{BalanceBy, BalanceSheetArgs, ReportCommand},
    chart::persisted_chart_with_history,
    storage::CliResult,
};

pub(crate) fn run(
    command: ReportCommand,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let output = match command {
        ReportCommand::LightningPnl(args) => lightning_pnl::run(&args, json_output, cancellation),
        ReportCommand::BalanceHistory(args) => {
            balance_history::run(&args, json_output, cancellation)
        }
        ReportCommand::PortfolioHistory(args) => {
            portfolio_history::run(&args, json_output, cancellation)
        }
        ReportCommand::BalanceSheet(args) => balance_sheet(&args, json_output, cancellation),
        ReportCommand::IncomeStatement(args) => {
            income_statement::run(&args, json_output, cancellation)
        }
        ReportCommand::Flows(args) => flows::run(&args, json_output, cancellation),
        ReportCommand::JournalEntries(args) => {
            journal_entries::run(&args, json_output, cancellation)
        }
        ReportCommand::Holdings(args) => holdings::run(&args, json_output, cancellation),
        ReportCommand::RealizedGains(args) => realized_gains::run(&args, json_output, cancellation),
        ReportCommand::Export(args) => export::run(&args, json_output, cancellation),
    }?;
    decorate_stale_report(output, json_output)
}

fn decorate_stale_report(output: String, json_output: bool) -> CliResult<String> {
    if !crate::presentation::allow_stale() {
        return Ok(output);
    }
    let engine = crate::book::open()?;
    let stale = engine.read()?.is_active_generation_stale()?;
    if !stale {
        return Ok(output);
    }
    if json_output {
        if let Ok(mut value) = serde_json::from_str::<Value>(&output)
            && let Some(obj) = value.as_object_mut()
        {
            obj.insert("journals_stale".to_owned(), Value::Bool(true));
            if obj.get("next_command").is_none_or(Value::is_null) {
                obj.insert(
                    "next_command".to_owned(),
                    Value::String("clams journals process".to_owned()),
                );
            }
            return Ok(serde_json::to_string(&value)?);
        }
        return Ok(output);
    }
    Ok(format!(
        "Warning: active journal generation is stale; run `clams journals process` to refresh.\n\n{output}"
    ))
}

fn balance_sheet(
    args: &BalanceSheetArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let from = crate::time_input::parse_optional("--from", args.from.as_deref(), None)?;
    let as_of = crate::time_input::parse_optional("--as-of", args.as_of.as_deref(), None)?
        .unwrap_or_else(crate::display::now_timestamp);
    let basis = if from.is_some() {
        BalanceBasis::Unknown
    } else {
        BalanceBasis::Inception
    };
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiats = fiat::parse_or_configured(&read, &args.fiat)?;
    let request = clams_engine::balance_sheet::BalanceSheetRequest::new(
        as_of,
        basis,
        account_options(args.by),
    )
    .with_from(from)
    .with_postings(postings::selection(&args.postings, &engine, &read)?)
    .with_read_limits(JournalReadLimits::default());
    let prepared = read.prepare_balance_sheet(&request, cancellation)?;
    let generation_metadata = prepared.generation_report_metadata()?;
    let chart = persisted_chart_with_history(&read, &generation_metadata.account_definitions)?;
    let assets = catalogue::assets(&generation_metadata)?;
    let metadata = catalogue::balance_metadata(&generation_metadata, &assets, args.by)?;
    let mut receipt = prepared.calculate(&chart, &metadata, cancellation)?;
    let other_network_issues =
        filter_balance_sheet_networks(&read, &mut receipt, args.network.as_deref())?;
    match output_file::destination(&args.output)? {
        Some(output_file::Destination::Csv(output)) => {
            let records = balance_sheet_csv::records(&receipt);
            return output_file::csv(
                &read,
                output,
                "clams.balance-sheet-csv.v1",
                json_output,
                |writer| clams_engine::report_file::write_csv_records(writer, records),
            );
        }
        Some(output_file::Destination::Pdf { path, paper }) => {
            let sections = build_balance_sheet_sections(
                &read,
                &receipt,
                &other_network_issues,
                &assets,
                &fiats,
                args,
            )?;
            return output_file::pdf(
                &read,
                path,
                paper,
                "clams.balance-sheet-pdf.v1",
                json_output,
                balance_sheet_document::TITLE,
                sections,
            );
        }
        None => {}
    }
    if json_output || crate::presentation::plain() {
        let mut doc = balance_sheet_json::receipt(
            &read,
            &receipt,
            &other_network_issues,
            &assets,
            &fiats,
            from,
        )?;
        if args.consolidate
            && let Some(obj) = doc.as_object_mut()
        {
            obj.insert(
                "consolidated".to_owned(),
                Value::Array(consolidate::balance_sheet_json(&read, &receipt, &fiats)?),
            );
        }
        return if json_output {
            Ok(crate::presentation::format_json(&doc)?)
        } else {
            Ok(crate::presentation::plain_record(&doc))
        };
    }
    let sections = build_balance_sheet_sections(
        &read,
        &receipt,
        &other_network_issues,
        &assets,
        &fiats,
        args,
    )?;
    document::text(balance_sheet_document::TITLE, sections)
}

fn build_balance_sheet_sections(
    read: &clams_engine::EngineRead<'_>,
    receipt: &clams_engine::balance_sheet::BalanceSheetReceipt,
    other_network_issues: &[clams_engine::api::JournalIssue],
    assets: &[clams_reports::AssetMetadata],
    fiats: &[clams_rates::FiatCode],
    args: &BalanceSheetArgs,
) -> CliResult<Vec<clams_reports::document::Section>> {
    let mut sections = balance_sheet_document::sections(
        read,
        receipt,
        other_network_issues,
        assets,
        fiats,
        balance_sheet_display(args),
    )?;
    if args.consolidate {
        sections.splice(
            0..0,
            consolidate::balance_sheet_sections(read, receipt, fiats, args.btc_unit)?,
        );
    }
    Ok(sections)
}

#[doc = "Loads an inception balance sheet broken down by connection for `clams balances`."]
pub(crate) fn load_balance_sheet_by_connection(
    read: &clams_engine::EngineRead<'_>,
    as_of: clams_ledger::Timestamp,
    network: Option<&str>,
    cancellation: &CancellationToken,
) -> CliResult<(
    clams_engine::balance_sheet::BalanceSheetReceipt,
    Vec<clams_reports::AssetMetadata>,
)> {
    let request = clams_engine::balance_sheet::BalanceSheetRequest::new(
        as_of,
        BalanceBasis::Inception,
        account_options(Some(BalanceBy::Connection)),
    )
    .with_read_limits(JournalReadLimits::default());
    let prepared = read.prepare_balance_sheet(&request, cancellation)?;
    let generation_metadata = prepared.generation_report_metadata()?;
    let chart = persisted_chart_with_history(read, &generation_metadata.account_definitions)?;
    let assets = catalogue::assets(&generation_metadata)?;
    let metadata =
        catalogue::balance_metadata(&generation_metadata, &assets, Some(BalanceBy::Connection))?;
    let mut receipt = prepared.calculate(&chart, &metadata, cancellation)?;
    let _other = filter_balance_sheet_networks(read, &mut receipt, network)?;
    Ok((receipt, assets))
}

fn filter_balance_sheet_networks(
    read: &clams_engine::EngineRead<'_>,
    receipt: &mut clams_engine::balance_sheet::BalanceSheetReceipt,
    selected: Option<&str>,
) -> CliResult<Vec<clams_engine::api::JournalIssue>> {
    let Some(selected) = selected else {
        return Ok(Vec::new());
    };
    let allowed = lots::report_networks(read, Some(selected))?;
    receipt
        .networks
        .retain(|network| allowed.iter().any(|name| name == &network.network));
    let selected_ids: std::collections::BTreeSet<String> = receipt
        .networks
        .iter()
        .flat_map(|network| network.issues.iter().map(|issue| issue.id.clone()))
        .collect();
    let mut other_network_issues = Vec::new();
    for issue in std::mem::take(&mut receipt.issues) {
        if selected_ids.contains(&issue.id) {
            receipt.issues.push(issue);
        } else {
            other_network_issues.push(issue);
        }
    }
    Ok(other_network_issues)
}

const fn balance_sheet_display(
    args: &BalanceSheetArgs,
) -> balance_sheet_document::BalanceSheetDisplay {
    balance_sheet_document::BalanceSheetDisplay {
        mode: if args.detail {
            balance_sheet_document::BalanceSheetMode::Detail
        } else {
            balance_sheet_document::BalanceSheetMode::Standard
        },
        btc_unit: args.btc_unit,
    }
}

const fn account_options(by: Option<BalanceBy>) -> AccountBalanceOptions {
    AccountBalanceOptions::new(match by {
        None => ConnectionBreakdown::Omit,
        Some(BalanceBy::Connection) => ConnectionBreakdown::Connection,
        Some(BalanceBy::Instrument) => ConnectionBreakdown::Instrument,
    })
}

#[doc = "Retained report issues as JSON, each with its connection, resolutions and reason."]
pub(super) fn issues_json(
    read: &clams_engine::EngineRead<'_>,
    issues: &[clams_engine::api::JournalIssue],
) -> CliResult<Vec<Value>> {
    issues
        .iter()
        .map(|issue| crate::journals::issue_report_json(read, issue))
        .collect()
}

use balance_sheet_json::{account_connection_json, origin_json, quantities_json};

const fn account_kind(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Asset => "asset",
        AccountKind::Liability => "liability",
        AccountKind::Equity => "equity",
        AccountKind::Income => "income",
        AccountKind::Expense => "expense",
        _ => "unknown",
    }
}

const fn normal_balance(balance: NormalBalance) -> &'static str {
    match balance {
        NormalBalance::Debit => "debit",
        NormalBalance::Credit => "credit",
        _ => "unknown",
    }
}

const fn provenance(value: Provenance) -> &'static str {
    match value {
        Provenance::System => "system",
        Provenance::Custom => "custom",
        _ => "unknown",
    }
}

const fn journal_coverage(coverage: JournalCoverage) -> &'static str {
    match coverage {
        JournalCoverage::Complete => "complete",
        JournalCoverage::Partial => "partial",
        JournalCoverage::Unknown | _ => "unknown",
    }
}

pub(crate) const fn balance_status(status: BalanceStatus) -> &'static str {
    match status {
        BalanceStatus::Complete => "complete",
        BalanceStatus::Incomplete => "incomplete",
        BalanceStatus::Unknown | _ => "unknown",
    }
}
