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
#[command(after_help = r#"Examples:
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval day
  clams report balance-history --from 2026-01-01 --to 2026-12-31 --interval quarter --view subtree --json
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval month --btc-unit btc
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval month --detail
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval week --tz +10:00 --json
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval day --limit 100 --json
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval day --account ACCOUNT_UUID --output history.csv
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval month --output - > history.csv
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval month --by instrument --json
  clams report balance-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval week --output history.pdf

Reads a fresh accepted journal generation offline. This command does not sync, process journals or fetch rates. It assumes an explicit known-zero opening before recorded history. All supporting history before --from contributes to the first sample. Missing coverage, retained issues and inactive user transfer links keep incomplete or unknown status explicit; they do not become zero balances.

--from and --to are optional RFC 3339 timestamps with timezones or YYYY-MM-DD calendar dates interpreted in --tz (midnight at the start of the day); omitted endpoints default to the book's earliest and latest published journals. Both endpoints are sampled inclusively and exactly once; equal endpoints produce one point. Calendar interiors are local midnights, Mondays for weeks, the first day for months, Jan/Apr/Jul/Oct 1 for quarters and Jan 1 for years. All journals at a cutoff, including timestamp ties, are included. --tz accepts UTC, a signed HH:MM fixed offset such as +10:00 or -04:00, or an IANA zone name such as America/New_York, whose daylight-saving changes move local midnights, and defaults to UTC. Cutoffs are printed in UTC. Reversed ranges are rejected.

Reports all chart account kinds and native asset units separately for every retained source network (use --network to select one); there is no combined network total or fiat conversion. --account (UUID or exact label) presents that account and its descendants and counts only their postings; --connection and --asset count only postings from that connection or in that asset. Omitted filters keep all postings. --view chooses whether JSON sample rows include direct, subtree or both (default: both). Direct and inclusive subtree views overlap; do not add them together. --by connection adds each connection's direct contribution beneath every account and asset, and --by instrument each wallet, node wallet, channel, managed account or unattributed position; these rows also overlap direct totals. Missing direct rows stay absent. Observed quantities remain available when absolute closing balances are unknown.

Default human and PDF output summarize uniform cutoff status once per network (expanding a Cutoff status table only when status, coverage, origin or closing availability changes across cutoffs) and show Assets, Liabilities and Equity accounts in canonical statement order with one column per cutoff. Pass --detail to also include Income and Expenses accounts (selecting an Income or Expense --account includes it automatically). Pass --btc-unit btc to format satoshi-denominated Bitcoin assets in whole BTC in human and PDF output (default: sat); JSON, --plain and CSV retain exact native units. --plain prints the JSON structure as flattened key/value lines (including CSV and PDF receipts).

--json emits clams.balance-history.v1 with top-level selection (assets), accounts (hoisted chart metadata), view, network samples (compact account balance rows keyed by id/key and asset_id), pagination (total_samples and next cursor), provenance, retained issues and next_command. Display output returns up to --limit samples per page (default 200, max 1000); pass next unchanged to --cursor with the same selection.

--output FILE writes one CSV by atomic replacement and prints a receipt; an existing destination is preserved at the receipt's preserved_previous path. --output - sends the CSV to stdout and the receipt to stderr; --json formats that receipt as clams.balance-history-csv.v1. CSV record_type is sample or account; view distinguishes overlapping direct, subtree, connection and instrument rows, which fill connection_id, connection_label, instrument_kind, instrument_id and instrument_label. Blank closing amounts mean unavailable; explicit zero amounts mean known zero. CSV timestamps use ISO 8601 UTC including extended years, and raw labels are escaped without spreadsheet-formula rewriting.

--output FILE.pdf (or --format pdf / --paper SIZE) writes the report as a PDF on A4 pages, or US Letter with --paper letter, by atomic replacement with the same receipt and preserved_previous; --json formats that receipt as clams.balance-history-pdf.v1. The PDF shows the report's parameters, status, coverage and issues as text and its rows as tables with the human output's columns and values. Each network has one table of sample cutoffs, statuses, coverage and origins and one of direct and subtree account rows keyed by cutoff; --by rows are in JSON and CSV only. It holds only text, tables and rules in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols; unsupported characters are refused. --output - --format pdf sends the PDF to stdout and is refused when stdout is a terminal.

At most 10,000 calendar cutoffs per network, including empty points, can be returned. Encoded output limits also apply. Reduce the range, use a coarser interval, narrow --limit or select an account subtree when a limit is reached. All samples and encoded output are staged before stdout; a late calculation or encoding error prints no report prefix. Reports leave the book unchanged.

Results go to stdout; errors go to stderr. Exit 0 means a report was produced, including incomplete or unknown status, so inspect each sample. Exit 1 means invalid values, missing books or catalogue facts, stale/unavailable journals, limits or output failures. Exit 2 means invalid command arguments. Ctrl-C interrupts the command with exit 130.
"#)]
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
    #[doc = "Maximum samples per network returned in one display page, from 1 through 1000 (default 200)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with = "output")]
    pub limit: Option<u32>,
    #[doc = "Opaque continuation cursor returned as next by the preceding display page."]
    #[arg(long, value_name = "CURSOR", conflicts_with = "output")]
    pub cursor: Option<String>,
    #[command(flatten)]
    pub output: super::ReportOutputArgs,
}
