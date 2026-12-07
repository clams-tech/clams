#![doc = "Calendar, subtree, pagination and output arguments for native-asset balance history."]

use clams_reports::balance_history::CalendarInterval;
use clap::{Args, ValueEnum};

use super::BtcDisplayUnit;

#[derive(Clone, Copy, ValueEnum)]
#[doc = "Local calendar boundaries between the exact inclusive history endpoints."]
pub(crate) enum HistoryInterval {
    #[doc = "Every local midnight."]
    Day,
    #[doc = "Local midnight on Mondays."]
    Week,
    #[doc = "Local midnight on each month's first day."]
    Month,
    #[doc = "Local midnight on the first day of each calendar quarter (Jan, Apr, Jul, Oct)."]
    Quarter,
    #[doc = "Local midnight on January 1 of each year."]
    Year,
}

impl From<HistoryInterval> for CalendarInterval {
    fn from(value: HistoryInterval) -> Self {
        match value {
            HistoryInterval::Day => Self::Day,
            HistoryInterval::Week => Self::Week,
            HistoryInterval::Month => Self::Month,
            HistoryInterval::Quarter => Self::Quarter,
            HistoryInterval::Year => Self::Year,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
#[doc = "Which balance roll-up views `report balance-history` includes on each account asset row."]
pub(crate) enum BalanceView {
    #[doc = "Include both direct and inclusive subtree views (overlapping; do not add together)."]
    #[default]
    Both,
    #[doc = "Include only direct postings on each account (non-overlapping)."]
    Direct,
    #[doc = "Include only inclusive subtree roll-ups on each account (non-overlapping across sibling roots)."]
    Subtree,
}

impl BalanceView {
    #[doc = "Stable lowercase view name emitted in JSON."]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Direct => "direct",
            Self::Subtree => "subtree",
        }
    }
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report balance-history --from 2026-01-01 --interval month --fiat USD --json\n\nJSON schema: clams.balance-history.v1 (CSV: clams.balance-history-csv.v1, PDF: clams.balance-history-pdf.v1). Run with --help for details.",
    after_long_help = r#"Examples:
  clams report balance-history --from 2026-01-01 --to 2026-12-31 --interval month --fiat USD --json
  clams report balance-history --interval quarter --view subtree --consolidate --json
  clams report balance-history --interval month --output history.csv

Samples native-asset account balances at inclusive calendar cutoffs between --from and --to (defaulting to earliest and latest journals) offline (pass --allow-stale to read the last published generation when stale).

--fiat defaults to the saved reporting currency and accepts comma-separated codes (e.g. USD,EUR) to value each cutoff using cached BTC-fiat rates. Supports --view (both|direct|subtree), --by (connection|instrument), --detail (include income/expense), --consolidate (cross-network tier summaries) and pagination (--limit default 50, max 1000, --cursor). Up to 10,000 cutoffs per network. JSON uses schema clams.balance-history.v1."#
)]
pub(crate) struct BalanceHistoryArgs {
    #[doc = "First inclusive sample instant (RFC 3339 or YYYY-MM-DD); defaults to the earliest journal."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Final inclusive sample instant (RFC 3339 or YYYY-MM-DD); defaults to the latest journal."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Local calendar boundaries between the exact endpoints."]
    #[arg(long, value_enum, default_value = "month", value_name = "INTERVAL")]
    pub interval: HistoryInterval,
    #[doc = "Select one retained source network; omitted reports each network separately."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[command(flatten)]
    pub postings: super::PostingFilters,
    #[doc = "Reporting time zone: UTC, signed HH:MM fixed offset or IANA zone name."]
    #[arg(
        long,
        default_value = "UTC",
        allow_hyphen_values = true,
        value_name = "ZONE"
    )]
    pub tz: String,
    #[doc = "Which balance roll-up view to emit per account asset row in JSON (default: both)."]
    #[arg(long, value_enum, default_value_t = BalanceView::Both, value_name = "VIEW")]
    pub view: BalanceView,
    #[doc = "Show each connection's or instrument's direct contribution to each account and asset balance."]
    #[arg(long, value_enum, value_name = "DIMENSION")]
    pub by: Option<super::BalanceBy>,
    #[doc = "Optional fiat currency code(s) to value each sample cutoff (comma-separated, e.g. USD,EUR)."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = "Include income and expense accounts alongside balance-sheet accounts in human and PDF output."]
    #[arg(long)]
    pub detail: bool,
    #[doc = "Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = "Maximum samples per network returned in one display page, from 1 through 1000 (default 50)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with = "output")]
    pub limit: Option<u32>,
    #[doc = "Opaque continuation cursor returned as next by the preceding display page."]
    #[arg(long, value_name = "CURSOR", conflicts_with = "output")]
    pub cursor: Option<String>,
    #[doc = "Consolidate compatible networks (e.g. bitcoin + liquid) into a tier summary alongside per-network sections."]
    #[arg(long)]
    pub consolidate: bool,
    #[doc = "Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub output: super::ReportOutputArgs,
}
