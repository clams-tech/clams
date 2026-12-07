#![doc = "Runs standalone income statements (profit and loss) with transaction-time fiat valuation and optional calendar period buckets."]

mod buckets;
mod calc;
mod csv;
mod document;
mod json;

use std::collections::BTreeMap;

use clams_chart::ChartOfAccounts;
use clams_engine::CancellationToken;
use clams_ledger::{AccountId, AssetId, Decimal, Timestamp, Zone};
use clams_rates::FiatCode;
use clams_reports::AssetMetadata;

use super::{history, lots::report_networks, output_file::Destination, postings};
use crate::args::report::IncomeStatementArgs;
use crate::storage::CliResult;

#[doc = "Aggregated fiat totals for one account, period, or network summary."]
#[derive(Default, Clone)]
pub(super) struct FiatBucket {
    pub total: Decimal,
    pub priced_postings: u64,
    pub unpriced_postings: u64,
    pub missing_rate_status: Option<&'static str>,
    pub next_command: Option<String>,
}

impl FiatBucket {
    pub(super) fn add_value(&mut self, value: Decimal) -> CliResult<()> {
        self.total = self
            .total
            .checked_add(value)
            .ok_or("income statement fiat sum overflow")?;
        self.priced_postings = self.priced_postings.saturating_add(1);
        Ok(())
    }

    pub(super) fn record_unpriced(&mut self, status: &'static str, next: Option<String>) {
        self.unpriced_postings = self.unpriced_postings.saturating_add(1);
        if self.missing_rate_status.is_none() {
            self.missing_rate_status = Some(status);
        }
        if self.next_command.is_none() {
            self.next_command = next;
        }
    }

    pub(super) fn status(&self) -> &'static str {
        if self.unpriced_postings == 0 {
            "complete"
        } else if self.priced_postings > 0 {
            "partial"
        } else {
            self.missing_rate_status.unwrap_or("unpriced")
        }
    }
}

#[doc = "Native-asset and transaction-time fiat totals for one income or expense account."]
#[derive(Default, Clone)]
pub(super) struct AccountTotals {
    pub native_by_asset: BTreeMap<AssetId, Decimal>,
    pub fiat: BTreeMap<String, FiatBucket>,
    pub posting_count: u64,
}

#[doc = "Aggregated income and expense ledgers for one network or calendar bucket."]
#[derive(Default, Clone)]
pub(super) struct StatementTotals {
    pub income: BTreeMap<AccountId, AccountTotals>,
    pub expenses: BTreeMap<AccountId, AccountTotals>,
    pub total_income_native: BTreeMap<AssetId, Decimal>,
    pub total_expenses_native: BTreeMap<AssetId, Decimal>,
    pub total_income_fiat: BTreeMap<String, FiatBucket>,
    pub total_expenses_fiat: BTreeMap<String, FiatBucket>,
}

#[doc = "One half-open calendar bucket `[from, to)` of an income statement."]
pub(super) struct PeriodStatement {
    pub from: Timestamp,
    pub to: Timestamp,
    pub totals: StatementTotals,
}

#[doc = "All income statement totals for one source network."]
pub(super) struct NetworkStatement {
    pub network: String,
    pub totals: StatementTotals,
    pub periods: Vec<PeriodStatement>,
}

#[doc = "Completed income statement calculation ready for JSON, CSV, PDF or human rendering."]
pub(super) struct IncomeStatementData {
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub interval: Option<&'static str>,
    pub timezone: Zone,
    pub fiats: Vec<FiatCode>,
    pub scanned_journals: u64,
    pub networks: Vec<NetworkStatement>,
    pub chart: ChartOfAccounts,
    pub assets: BTreeMap<AssetId, AssetMetadata>,
    pub generation: u64,
    pub root_revision: u64,
}

pub(super) fn run(
    args: &IncomeStatementArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let timezone = history::timezone(&args.tz)?;
    let parsed_from =
        crate::time_input::parse_optional("--from", args.from.as_deref(), Some(timezone))?;
    let parsed_to = crate::time_input::parse_optional("--to", args.to.as_deref(), Some(timezone))?;
    if let (Some(start), Some(end)) = (parsed_from, parsed_to)
        && start > end
    {
        return Err("--from must not be after --to".into());
    }
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiats = super::fiat::parse_or_configured(&read, &args.fiat)?;
    let selection = postings::selection(&args.postings, &engine, &read)?;
    let allowed_networks = args
        .network
        .as_deref()
        .map(|selected| report_networks(&read, Some(selected)))
        .transpose()?;
    let data = calc::calculate(&calc::CalcInput {
        read: &read,
        interval: args.interval,
        parsed_from,
        parsed_to,
        timezone,
        fiats: &fiats,
        selection: &selection,
        allowed_networks: allowed_networks.as_deref(),
        cancellation,
    })?;
    match super::output_file::destination(&args.output)? {
        Some(Destination::Csv(output)) => {
            let records = csv::records(&data)?;
            super::output_file::csv(
                &read,
                output,
                "clams.income-statement-csv.v1",
                json_output,
                |writer| clams_engine::report_file::write_csv_records(writer, records),
            )
        }
        Some(Destination::Pdf { path, paper }) => super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.income-statement-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(&data, args.btc_unit)?,
        ),
        None => display(&data, args.btc_unit, args.consolidate, json_output),
    }
}

fn display(
    data: &IncomeStatementData,
    btc_unit: crate::args::report::BtcDisplayUnit,
    consolidate: bool,
    json_output: bool,
) -> CliResult<String> {
    if json_output {
        let mut doc = json::receipt(data)?;
        if consolidate
            && let Some(obj) = doc.as_object_mut()
            && let Some(nets) = obj.get("networks").and_then(serde_json::Value::as_array)
        {
            let tiers = super::consolidate::summarize_network_entries(nets);
            obj.insert("consolidated".to_owned(), serde_json::Value::Array(tiers));
        }
        Ok(crate::presentation::format_json(&doc)?)
    } else if crate::presentation::plain() {
        let mut doc = json::receipt(data)?;
        if consolidate
            && let Some(obj) = doc.as_object_mut()
            && let Some(nets) = obj.get("networks").and_then(serde_json::Value::as_array)
        {
            let tiers = super::consolidate::summarize_network_entries(nets);
            obj.insert("consolidated".to_owned(), serde_json::Value::Array(tiers));
        }
        Ok(crate::presentation::plain_record(&doc))
    } else {
        super::document::text(document::TITLE, document::sections(data, btc_unit)?)
    }
}
