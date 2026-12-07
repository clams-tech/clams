#![doc = "Calendar and metric arguments for native Bitcoin portfolio history."]

use clap::{Args, ValueEnum};

use super::{BtcDisplayUnit, LotSelectionArgs, balance_history::HistoryInterval};

#[doc = "Already-calculated portfolio quantity selected for presentation."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum PortfolioMetric {
    #[doc = "Economic inventory value in the registered fiat."]
    Value,
    #[doc = "Known total acquisition basis in the registered reporting fiat."]
    Basis,
    #[doc = "Economic inventory quantity in native satoshis."]
    Quantity,
}

#[doc = "Optional per-sample balance breakdown dimension for portfolio history."]
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum PortfolioBy {
    #[doc = "Break each cutoff's Bitcoin holdings down by connection (wallet or node)."]
    Connection,
    #[doc = "Break each cutoff's Bitcoin holdings down by asset account."]
    Account,
}

impl PortfolioBy {
    #[doc = "Stable lowercase dimension name emitted in JSON."]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::Account => "account",
        }
    }
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report portfolio-history --interval month --fiat USD,EUR --json\n\nJSON schema: clams.portfolio-history.v1 (CSV: clams.portfolio-history-csv.v1, PDF: clams.portfolio-history-pdf.v1). Run with --help for details.",
    after_long_help = r#"Examples:
  clams report portfolio-history --interval month --fiat USD,EUR --json
  clams report portfolio-history --from 2026-01-01 --interval week --metric quantity --btc-unit btc
  clams report portfolio-history --interval month --output portfolio.csv

Samples Bitcoin/L-BTC quantity, acquisition cost basis and market value at inclusive calendar cutoffs offline (pass --allow-stale to read the last published generation when stale).

--fiat defaults to the saved reporting currency and accepts comma-separated codes (e.g. USD,EUR), computed in a single journal scan. --metric chooses value (default), basis or quantity for human/PDF display; JSON includes all metrics and per-fiat valuations on each sample with deduplicated per-network coverage_issues.

Supports --by (connection|account), --consolidate (cross-network tier summaries) and pagination (--limit default 50, max 1000, --cursor). Up to 10,000 cutoffs per network. JSON uses schema clams.portfolio-history.v1."#
)]
pub(crate) struct PortfolioHistoryArgs {
    #[command(flatten)]
    pub selection: LotSelectionArgs,
    #[doc = "Registered reporting currency code(s) for basis and value (comma-separated, e.g. USD,EUR)."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = "Optional per-sample breakdown by connection (wallet/node) or account."]
    #[arg(long, value_enum, value_name = "DIMENSION")]
    pub by: Option<PortfolioBy>,
    #[doc = "First inclusive sample instant (RFC 3339 or YYYY-MM-DD); defaults to the earliest journal."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Final inclusive sample instant (RFC 3339 or YYYY-MM-DD); defaults to the latest journal."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Local calendar boundaries between the exact endpoints."]
    #[arg(long, value_enum, default_value = "month", value_name = "INTERVAL")]
    pub interval: HistoryInterval,
    #[doc = "Reporting time zone: UTC, signed HH:MM fixed offset or IANA zone name."]
    #[arg(
        long,
        default_value = "UTC",
        allow_hyphen_values = true,
        value_name = "ZONE"
    )]
    pub tz: String,
    #[doc = "Select economic value, total known basis or native quantity."]
    #[arg(long, value_enum, default_value = "value", value_name = "METRIC")]
    pub metric: PortfolioMetric,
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
