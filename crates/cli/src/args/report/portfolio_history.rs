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
#[command(after_help = r#"Examples:
  clams report portfolio-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval day
  clams report portfolio-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval month --metric quantity --btc-unit btc
  clams report portfolio-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval week --metric quantity --json
  clams report portfolio-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval day --metric basis --fiat AUD --tz +10:00
  clams report portfolio-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval day --metric quantity --plain
  clams report portfolio-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval month --output - > portfolio.csv
  clams report portfolio-history --from 2026-11-01T00:00:00Z --to 2026-12-01T00:00:00Z --interval month --output portfolio.pdf

Reads native Bitcoin economic inventory from a fresh accepted journal generation, offline in one committed read. BTC is selected automatically. --fiat defaults to the registered reporting currency selected by setup or settings; it never creates a missing asset. An explicit --method or gains-policy flag overrides the saved settings choice, with FIFO used when neither is set; realized-gains --help describes all nine cost methods and policy flags. This command does not sync, process journals, fetch rates or write the book.

--from and --to are optional RFC 3339 timestamps with timezones or YYYY-MM-DD calendar dates interpreted in --tz (midnight at the start of the day); omitted endpoints default to the book's earliest and latest published journals. Both endpoints are sampled inclusively and exactly once; equal bounds produce one point. All supporting inception history before --from contributes, and all source journals tied at a cutoff are included. Calendar interiors use local midnights, Monday weeks, first-of-month, calendar quarter (Jan/Apr/Jul/Oct 1) and calendar year (Jan 1) boundaries. --tz defaults to UTC and accepts UTC, a signed HH:MM fixed offset such as +10:00 or -04:00, or an IANA zone name such as Australia/Sydney, whose daylight-saving changes move local midnights. Cutoffs are shown in UTC. Market-pricing hours use the existing supported 2009-01-01 through 2100-01-01 UTC range; unsupported hours are rejected.

--metric defaults to value in the registered fiat. Basis also uses fiat; quantity uses satoshis at precision 3. Fiat basis and value use precision 2. Each lot pool is reported separately; --network selects one pool. L-BTC stays in its Liquid network pool. A bound peg uses the Liquid confirmation price for both legs. Each leg keeps its own confirmation time, and the received asset gets a new basis.

Source completeness, unknown acquisition basis and missing market prices are separate facts. Known basis is an explicit subtotal when unknown_basis_quantity is nonzero; total basis is then unavailable. A Found market quote can value reached inventory with unknown acquisition basis. Stale and Missing never provide fiat value, even for zero inventory. Quotes retain their original precision and evidence, and future quotes are never substituted. If any sample lacks a usable price, the network’s next_command names the rate sync for the selected fiat.

Unpaired Lightning legs and inactive user links fold as separate unknowns with partial coverage. Later activity still contributes to every sample.

Default human and PDF output show a top Summary (sample count, start and end values) for multi-cutoff ranges followed by a table per network with units in column headers, naming the selected metric explicitly and omitting Unknown basis when every sample is zero. Pass --btc-unit btc to format Bitcoin quantities in whole BTC in human and PDF output (default: sat); JSON, --plain and CSV retain exact satoshis. --plain prints the JSON fields as flattened key/value lines (including CSV and PDF receipts). --json emits clams.portfolio-history.v1 with the requested calendar and metric, each network's source generation, revision, total_samples and scalar samples with explicit coverage, quantities, basis and original price states, plus top-level next cursor and next_command. Display output returns up to --limit samples per page (default 200, max 1000); pass next unchanged to --cursor with the same selection. Amounts use exact {value,precision} objects; null means unavailable.

--output FILE writes CSV by atomic replacement and prints a receipt; an existing destination is preserved at the receipt's preserved_previous path. --output - sends CSV to stdout and the receipt to stderr; --json formats that receipt as clams.portfolio-history-csv.v1. CSV has one record per network sample with every metric (quantity_sats, known_basis, unknown_basis_quantity_sats, basis, value) regardless of --metric, plus market_rate_status, market_price and market_rate_age_hours. Amounts are exact decimals; a blank field means unavailable, never zero.

--output FILE.pdf (or --format pdf / --paper SIZE) writes the report as a PDF on A4 pages, or US Letter with --paper letter, by atomic replacement with the same receipt and preserved_previous; --json formats that receipt as clams.portfolio-history-pdf.v1. The PDF shows the report's parameters, status, coverage and issues as text and its rows as tables with the human output's columns and values. Like the human output it shows the selected --metric. It holds only text, tables and rules in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols; unsupported characters are refused. --output - --format pdf sends the PDF to stdout and is refused when stdout is a terminal.

At most 10,000 requested calendar cutoffs per network can be returned. Encoded output limits also apply. Reduce the range or use a coarser interval when a limit is reached. The complete result is calculated before stdout; errors go to stderr.

Exit 0 means a report was produced, including partial, unknown or unpriced results; inspect each point's status and values. Exit 1 means invalid values, missing books/assets, stale journals, unsupported pricing hours, limits or output failures. Exit 2 means invalid command arguments. Ctrl-C interrupts with exit 130.
"#)]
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
    #[doc = "Maximum samples per network returned in one display page, from 1 through 1000 (default 200)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with = "output")]
    pub limit: Option<u32>,
    #[doc = "Opaque continuation cursor returned as next by the preceding display page."]
    #[arg(long, value_name = "CURSOR", conflicts_with = "output")]
    pub cursor: Option<String>,
    #[command(flatten)]
    pub output: super::ReportOutputArgs,
}
