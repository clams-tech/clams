#![doc = r" The report command: balance sheets and histories, holdings, journal entries and realized gains."]

mod balance_history;
mod balance_sheet_csv;
mod balance_sheet_document;
mod balance_text;
mod bounded;
mod catalogue;
mod document;
mod export;
mod flows;
pub(crate) mod gains_policy;
mod history;
mod holdings;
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
use clams_ledger::{
    EntrySide,
    balances::{BalanceBasis, BalanceOrigin, BalanceStatus, JournalCoverage, NetBalance},
};
use clams_reports::{
    AssetMetadata,
    account_balances::{
        AccountAssetRow, AccountBalanceOptions, AccountBalanceRow, AccountConnectionRow,
        BalanceQuantities, ConnectionBreakdown,
    },
};
use serde_json::{Value, json};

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
    match command {
        ReportCommand::LightningPnl(args) => lightning_pnl::run(&args, json_output, cancellation),
        ReportCommand::BalanceHistory(args) => {
            balance_history::run(&args, json_output, cancellation)
        }
        ReportCommand::PortfolioHistory(args) => {
            portfolio_history::run(&args, json_output, cancellation)
        }
        ReportCommand::BalanceSheet(args) => balance_sheet(&args, json_output, cancellation),
        ReportCommand::Flows(args) => flows::run(&args, json_output, cancellation),
        ReportCommand::JournalEntries(args) => {
            journal_entries::run(&args, json_output, cancellation)
        }
        ReportCommand::Holdings(args) => holdings::run(&args, json_output, cancellation),
        ReportCommand::RealizedGains(args) => realized_gains::run(&args, json_output, cancellation),
        ReportCommand::Export(args) => export::run(&args, json_output, cancellation),
    }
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
    if let Some(selected) = args.network.as_deref() {
        let allowed = lots::report_networks(&read, Some(selected))?;
        receipt
            .networks
            .retain(|network| allowed.iter().any(|name| name == &network.network));
    }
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
            return output_file::pdf(
                &read,
                path,
                paper,
                "clams.balance-sheet-pdf.v1",
                json_output,
                balance_sheet_document::TITLE,
                balance_sheet_document::sections(&receipt, &assets, balance_sheet_display(args))?,
            );
        }
        None => {}
    }
    if json_output {
        Ok(crate::presentation::format_json(&json_receipt(
            &read, &receipt, &assets, from,
        )?)?)
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&json_receipt(
            &read, &receipt, &assets, from,
        )?))
    } else {
        document::text(
            balance_sheet_document::TITLE,
            balance_sheet_document::sections(&receipt, &assets, balance_sheet_display(args))?,
        )
    }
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

fn json_receipt(
    read: &clams_engine::EngineRead<'_>,
    receipt: &clams_engine::balance_sheet::BalanceSheetReceipt,
    assets: &[AssetMetadata],
    from: Option<clams_ledger::Timestamp>,
) -> CliResult<Value> {
    let next_command = if !receipt.issues.is_empty() {
        Some("clams journals issues list")
    } else if receipt
        .networks
        .iter()
        .any(|network| network.report.account_balances().coverage() == JournalCoverage::Partial)
    {
        Some("clams connection sync")
    } else {
        None
    };
    Ok(json!({
        "schema": "clams.balance-sheet.v1",
        "from": from.map(clams_ledger::Timestamp::to_rfc3339),
        "selection": catalogue::selection_json(assets),
        "networks": receipt.networks.iter().map(network_json).collect::<Vec<_>>(),
        "provenance": balance_sheet_provenance_json(receipt),
        "issues": issues_json(read, &receipt.issues)?,
        "next_command": next_command,
    }))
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

fn network_json(section: &clams_engine::balance_sheet::NetworkBalanceSheet) -> Value {
    let report = &section.report;
    let balances = report.account_balances();
    json!({
        "network": section.network,
        "as_of": balances.as_of().to_rfc3339(),
        "status": balance_status(balances.status()),
        "coverage": journal_coverage(balances.coverage()),
        "origin": origin_json(balances.origin()),
        "views_overlap": true,
        "accounts": balances.accounts().iter().map(account_json).collect::<Vec<_>>(),
        "totals": report.totals().iter().map(balance_sheet_total_json).collect::<Vec<_>>(),
    })
}

fn account_json(row: &AccountBalanceRow) -> Value {
    let account = row.account();
    json!({
        "id": account.id().to_string(),
        "key": account.key().as_str(),
        "label": account.label().as_str(),
        "kind": account_kind(account.kind()),
        "normal_balance": normal_balance(account.normal_balance()),
        "provenance": provenance(account.provenance()),
        "parent_id": account.parent_id().map(|id| id.to_string()),
        "assets": row.assets().iter().map(account_asset_json).collect::<Vec<_>>(),
    })
}

fn account_asset_json(row: &AccountAssetRow) -> Value {
    json!({
        "asset": asset_json(row.asset()),
        "views_overlap": true,
        "connection_rows_are_direct_alternatives": true,
        "direct": row.direct().map(quantities_json),
        "subtree": quantities_json(row.subtree()),
        "connections": row.connections().iter().map(account_connection_json).collect::<Vec<_>>(),
    })
}

fn account_connection_json(row: &AccountConnectionRow) -> Value {
    let connection = row.connection();
    let id = connection.id().to_string();
    let label = connection.label();
    let deleted = connection.is_deleted();
    let quantities = quantities_json(row.quantities());
    let instrument = row.instrument().map(|instrument| {
        json!({
            "kind": instrument.kind().as_str(),
            "id": instrument.reference(),
            "label": row.instrument_label(),
        })
    });
    ::serde_json::json!({
        "id": id,
        "label": label,
        "deleted": deleted,
        "instrument": instrument,
        "quantities": quantities,
    })
}

fn balance_sheet_total_json(
    total: &clams_reports::balance_sheet::BalanceSheetAssetTotals,
) -> Value {
    let asset = asset_json(total.asset());
    let assets = net_json(total.assets());
    let liabilities = net_json(total.liabilities());
    let equity = net_json(total.equity());
    let unclosed_earnings = net_json(total.unclosed_earnings());
    let total_equity = net_json(total.total_equity());
    let total_liabilities_and_equity = net_json(total.total_liabilities_and_equity());
    let residual = net_json(total.residual());
    ::serde_json::json!({
        "asset": asset,
        "assets": assets,
        "liabilities": liabilities,
        "equity": equity,
        "unclosed_earnings": unclosed_earnings,
        "total_equity": total_equity,
        "total_liabilities_and_equity": total_liabilities_and_equity,
        "residual": residual,
    })
}

fn balance_sheet_provenance_json(
    receipt: &clams_engine::balance_sheet::BalanceSheetReceipt,
) -> Value {
    let generation = &receipt.generation;
    let root_revision = receipt.root_revision;
    let stream = ::serde_json::json!({
        "journals": receipt.stream.journals,
        "samples": receipt.stream.samples,
        "emitted_rows": receipt.stream.emitted_rows,
        "balance_keys": receipt.stream.balance_keys,
    });
    let scanned_journals = receipt.scanned_journals;
    let excluded_journals = receipt.excluded_journals;
    let issue_evidence_complete = receipt.issue_evidence_complete;
    ::serde_json::json!({
        "generation": generation,
        "root_revision": root_revision,
        "stream": stream,
        "scanned_journals": scanned_journals,
        "excluded_journals": excluded_journals,
        "issue_evidence_complete": issue_evidence_complete,
    })
}

fn quantities_json(quantities: BalanceQuantities) -> Value {
    json!({
        "movement": {
            "debit": lots::json::amount_json(quantities.movement_debits()),
            "credit": lots::json::amount_json(quantities.movement_credits()),
        },
        "opening": quantities.opening().map(net_json),
        "observed_net": net_json(quantities.observed_net()),
    })
}

fn net_json(net: NetBalance) -> Value {
    json!({
        "side": net.side().map(EntrySide::as_str),
        "amount": lots::json::amount_json(net.amount()),
    })
}

fn asset_json(asset: &AssetMetadata) -> Value {
    json!({
        "id": asset.id().to_string(),
        "code": asset.code(),
        "unit": asset.unit(),
        "precision": asset.precision(),
    })
}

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

const fn balance_status(status: BalanceStatus) -> &'static str {
    match status {
        BalanceStatus::Complete => "complete",
        BalanceStatus::Incomplete => "incomplete",
        BalanceStatus::Unknown | _ => "unknown",
    }
}

fn origin_json(origin: &BalanceOrigin) -> Value {
    match origin {
        BalanceOrigin::Inception => json!({ "kind": "inception" }),
        BalanceOrigin::Opening { reference, as_of } => json!({
            "kind": "opening",
            "reference": reference.as_str(),
            "as_of": as_of.to_rfc3339(),
        }),
        BalanceOrigin::Unknown | _ => json!({ "kind": "unknown" }),
    }
}
