#![doc = "Arguments for the standalone income statement (profit and loss) report."]

use clap::Args;

use super::{BtcDisplayUnit, PostingFilters, ReportOutputArgs, balance_history::HistoryInterval};

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report income-statement --from 2026-01-01 --interval month --fiat USD --json\n\nJSON schema: clams.income-statement.v1 (CSV: clams.income-statement-csv.v1, PDF: clams.income-statement-pdf.v1). Run with --help for details.",
    after_long_help = r#"Examples:
  clams report income-statement --fiat USD
  clams report income-statement --from 2026-01-01 --to 2027-01-01 --interval month --fiat USD,EUR --json
  clams report income-statement --fiat USD --output pnl.csv --json

Aggregates Income (credit minus debit) and Expense (debit minus credit) postings over half-open [--from, --to) offline (pass --allow-stale to read the last published generation when stale).

--fiat defaults to the saved reporting currency and accepts comma-separated codes (e.g. USD,EUR). Each posting is valued at its own timestamp using manual event rates (`metadata set --rate`) or cached rates, summed at full precision before rounding. Missing rates stay explicit. Pass --interval with --tz for periodic buckets and --consolidate for cross-network tier summaries. JSON uses schema clams.income-statement.v1."#
)]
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
    #[doc = "Consolidate compatible networks (e.g. bitcoin + liquid) into a tier summary alongside per-network sections."]
    #[arg(long)]
    pub consolidate: bool,
    #[doc = "Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}
