#![doc = "Arguments for the standalone income statement (profit and loss) report."]

use clap::Args;

use super::{BtcDisplayUnit, PostingFilters, ReportOutputArgs, balance_history::HistoryInterval};

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams report income-statement --fiat USD
  clams report income-statement --from 2026-01-01 --to 2027-01-01 --interval month --fiat USD,EUR --json
  clams report income-statement --from 2026-11-01 --to 2026-12-01 --btc-unit btc
  clams report income-statement --fiat USD --output pnl.csv --json
  clams report income-statement --fiat USD --output pnl.pdf

Reads a fresh accepted journal generation offline without modifying the book. Aggregates Income (credit minus debit) and Expense (debit minus credit) postings over the half-open window [--from, --to).

When --fiat is passed (comma-separated, e.g. USD,EUR), each income and expense posting is valued at its own journal timestamp using stored exchange rates (honoring any manual event rate set via metadata set --rate). Missing or stale rates remain explicit and never default to zero.

Pass --interval (day, week, month, quarter or year) with --tz to break the income statement into consecutive calendar periods in one call.

JSON uses schema clams.income-statement.v1. Results go to stdout; errors go to stderr. Exit 0 means a report was produced, including unpriced rows; exit 1 means invalid input, missing book or unavailable/stale journals; exit 2 means invalid command arguments."#)]
pub(crate) struct IncomeStatementArgs {
    #[doc = "Optional inclusive RFC 3339 or YYYY-MM-DD period start (interpreted in --tz)."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Optional exclusive RFC 3339 or YYYY-MM-DD period end (interpreted in --tz)."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Optional calendar bucket size for periodic income and expense breakdowns."]
    #[arg(long, value_enum, value_name = "INTERVAL")]
    pub interval: Option<HistoryInterval>,
    #[doc = "Reporting time zone for YYYY-MM-DD bounds and --interval buckets (default: UTC)."]
    #[arg(
        long,
        default_value = "UTC",
        allow_hyphen_values = true,
        value_name = "ZONE"
    )]
    pub tz: String,
    #[doc = "Optional fiat currency code(s) for transaction-time valuation (comma-separated, e.g. USD,EUR)."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = "Select one retained source network; omitted reports each network separately."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[command(flatten)]
    pub postings: PostingFilters,
    #[doc = "Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}
