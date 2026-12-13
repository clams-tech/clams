#![doc = r" Arguments of the report commands."]

use clams_lots::SelectionPolicy;
use clap::ValueEnum;

use super::{Args, Subcommand};

mod balance_history;
mod gains;
pub(crate) use gains::{
    CutoverModeArg, FeePolicyArg, GainsMethod, GainsPolicyArgs, GainsPolicyRuleArgs, HeldArg,
    HoldingArg, LongTermTaxArg, PeriodArg, ScopeArg,
};
mod export;
pub(crate) use export::ExportArgs;
mod flows;
pub(crate) use flows::FlowsArgs;
mod income_statement;
pub(crate) use income_statement::IncomeStatementArgs;
mod lightning_pnl;
pub(crate) use lightning_pnl::LightningPnlArgs;
mod output;
mod portfolio_history;
mod postings;
pub(crate) use balance_history::{BalanceHistoryArgs, BalanceView, HistoryInterval};
pub(crate) use output::{PdfOutputArgs, ReportFormat, ReportOutputArgs};
pub(crate) use portfolio_history::{PortfolioBy, PortfolioHistoryArgs, PortfolioMetric};
pub(crate) use postings::PostingFilters;

#[doc = r" Direct alternatives to account totals a balance report adds beneath each account and asset."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum BalanceBy {
    #[doc = r" One row per connection."]
    Connection,
    #[doc = r" One row per instrument: a wallet, node wallet, channel, managed account or unattributed position."]
    Instrument,
}

#[doc = r" Display unit for satoshi-denominated Bitcoin assets in human and PDF reports."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum BtcDisplayUnit {
    #[doc = r" Display Bitcoin quantities in satoshis (catalogue native unit; shows 3 decimal places when millisatoshis are non-zero)."]
    #[default]
    Sat,
    #[doc = r" Display Bitcoin quantities in whole millisatoshis (1 sat = 1,000 msat)."]
    Msat,
    #[doc = r" Display Bitcoin quantities in whole BTC (8 decimals, or 11 when millisatoshis are non-zero)."]
    Btc,
}

#[doc = r" Lot selection method for disposals."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum LotMethod {
    #[doc = r" Consume the earliest acquisition first."]
    Fifo,
    #[doc = r" Consume the latest acquisition first."]
    Lifo,
    #[doc = r" Consume the highest unit cost first."]
    Hifo,
    #[doc = r" Consume the lowest unit cost first."]
    Lofo,
    #[doc = r" Dispose of the average cost pro rata across open lots."]
    AverageCost,
}

impl From<LotMethod> for SelectionPolicy {
    fn from(method: LotMethod) -> Self {
        match method {
            LotMethod::Fifo => Self::Fifo,
            LotMethod::Lifo => Self::Lifo,
            LotMethod::Hifo => Self::Hifo,
            LotMethod::Lofo => Self::Lofo,
            LotMethod::AverageCost => Self::AverageCost,
        }
    }
}

#[doc = "Network selection and cost method shared by Bitcoin lot reports."]
#[derive(Args)]
pub(crate) struct LotSelectionArgs {
    #[doc = r" Select one retained source network; omitted reports each network separately."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[doc = r" Cost method, overriding the saved gains policy; otherwise the saved policy, saved lot method or FIFO."]
    #[arg(long, value_enum, value_name = "METHOD")]
    pub method: Option<GainsMethod>,
    #[command(flatten)]
    pub rules: GainsPolicyRuleArgs,
}

#[derive(Subcommand)]
pub(crate) enum ReportCommand {
    #[doc = "Show node operating profit, time-weighted capital and annualized yield from saved policy choices."]
    LightningPnl(LightningPnlArgs),
    #[doc = "Show native account balances at inclusive calendar cutoffs."]
    BalanceHistory(BalanceHistoryArgs),
    #[doc = "Show Bitcoin quantities, basis and value at inclusive calendar cutoffs."]
    PortfolioHistory(PortfolioHistoryArgs),
    #[doc = r" Show native-unit balances and statement totals through an inclusive cutoff."]
    #[doc = r""]
    #[doc = r" Reports every asset the journals reference, with the code, unit and precision registered"]
    #[doc = r" in the asset catalogue."]
    BalanceSheet(BalanceSheetArgs),
    #[doc = r" Show income, expenses and net income with optional transaction-time fiat valuations and period buckets."]
    IncomeStatement(IncomeStatementArgs),
    #[doc = r" Show directed external inflows, pairwise wallet-to-wallet internal transfers and external outflows."]
    Flows(FlowsArgs),
    #[doc = r" Show complete whole-journal rows in a half-open timestamp range."]
    JournalEntries(JournalEntriesArgs),
    #[doc = r" Show remaining Bitcoin lots folded from the accepted journal generation."]
    Holdings(HoldingsArgs),
    #[doc = r" Show realized gains from lots folded from the accepted journal generation, valued from each trade's own proceeds or else stored exchange rates."]
    RealizedGains(RealizedGainsArgs),
    #[doc = r" Render one tax year of realized gains through an installed report plugin into files and a PDF."]
    Export(ExportArgs),
}

impl ReportCommand {
    #[doc = "Whether the selected report command opted into reading a stale journal generation."]
    pub(crate) const fn allow_stale(&self) -> bool {
        match self {
            Self::LightningPnl(args) => args.allow_stale,
            Self::BalanceHistory(args) => args.allow_stale,
            Self::PortfolioHistory(args) => args.allow_stale,
            Self::BalanceSheet(args) => args.allow_stale,
            Self::IncomeStatement(args) => args.allow_stale,
            Self::Flows(args) => args.allow_stale,
            Self::JournalEntries(args) => args.allow_stale,
            Self::Holdings(args) => args.allow_stale,
            Self::RealizedGains(args) => args.allow_stale,
            Self::Export(args) => args.allow_stale,
        }
    }
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report realized-gains --from 2026-01-01 --to 2027-01-01 --fiat USD --json\n\nJSON schema: clams.realized-gains.v1 (CSV receipt: clams.realized-gains-csv.v1, PDF receipt: clams.realized-gains-pdf.v1). Run with --help for cost methods and details.",
    after_long_help = r#"Examples:
  clams report realized-gains --from 2026-01-01 --to 2027-01-01 --fiat USD --json
  clams report realized-gains --method average-cost --summary-only --json
  clams report realized-gains --output gains.csv --json
  clams report realized-gains --output gains.pdf --paper letter

Computes realized Bitcoin/L-BTC gains offline from the accepted journal generation (pass --allow-stale to read the last published generation when stale). Uses the whole history to establish acquisition basis, then filters disposals to [--from, --to).

--fiat defaults to the saved reporting currency and accepts comma-separated codes (e.g. USD,EUR). Manual event rates (`metadata set --rate`) take precedence, followed by recorded trade proceeds and cached BTC-fiat rates (`rates sync`). Unknown basis, missing rates and provisional disposals remain explicit.

Cost methods: fifo, lifo, hifo, lofo, average-cost, specific-identification (uses `designation set`), tax-optimized (needs --long-term), periodic-average (--period) and portfolio-proportional. Supports --scope custody, --match rules and --loss-deferral BEFORE:AFTER with --tz. Without --method, applies the saved gains policy or FIFO.

Display pages default to 50 rows per network (--limit up to 1000, --cursor for next page, --summary-only to omit rows). --output FILE writes CSV (unlimited streaming) or PDF (.pdf / --format pdf). JSON uses schema clams.realized-gains.v1 with per-network currencies and optional --consolidate tier summaries. Exit 0 includes incomplete reports; exit 1 means invalid input, stale journals or storage failure; exit 2 means invalid arguments."#
)]
pub(crate) struct RealizedGainsArgs {
    #[doc = r" Select one retained source network; omitted reports each network separately."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[doc = r" Cost method, overriding the saved gains policy; otherwise the saved policy, saved lot method or FIFO."]
    #[arg(long, value_enum, value_name = "METHOD")]
    pub method: Option<GainsMethod>,
    #[command(flatten)]
    pub policy: GainsPolicyArgs,
    #[doc = "Registered reporting currency code(s) for costs and proceeds (comma-separated, e.g. USD,EUR)."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = r" Inclusive RFC 3339 or YYYY-MM-DD lower bound on disposal recognition time."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = r" Exclusive RFC 3339 or YYYY-MM-DD upper bound on disposal recognition time."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = r" Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = r" Omit individual disposal rows from JSON and human output, returning only status, totals and summary."]
    #[arg(long, conflicts_with_all = ["limit", "cursor", "output"])]
    pub summary_only: bool,
    #[doc = r" Maximum disposal rows per network returned in one display page (default 50, max 1000)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with_all = ["summary_only", "output"])]
    pub limit: Option<u32>,
    #[doc = r" Opaque continuation cursor returned as next by the preceding display page."]
    #[arg(long, value_name = "CURSOR", conflicts_with_all = ["summary_only", "output"])]
    pub cursor: Option<String>,
    #[doc = r" Consolidate compatible networks (e.g. bitcoin + liquid) into a tier summary alongside per-network sections."]
    #[arg(long)]
    pub consolidate: bool,
    #[doc = r" Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report journal-entries --from 2026-11-01 --limit 50 --json\n\nJSON schema: clams.journal-entries.v1 (CSV receipt: clams.journal-entries-csv.v1, PDF receipt: clams.journal-entries-pdf.v1). Run with --help for details.",
    after_long_help = r#"Examples:
  clams report journal-entries --from 2026-11-01 --limit 50 --json
  clams report journal-entries --connection "My node" --kind payment --note-contains invoice
  clams report journal-entries --output journals.csv --json
  clams report journal-entries --output journals.pdf

Reads whole-journal posting rows over the half-open window [--from, --to) offline (pass --allow-stale to read the last published generation when stale). Filters match `journals list` (connection, account, kind, --exclude-kind, asset, tag, note, search, amount).

--fiat defaults to the saved reporting currency and accepts comma-separated codes (e.g. USD,EUR). Use --limit (1..=1000) and --cursor to page large ranges without hitting display bounds, or --output FILE to stream an unlimited full-ledger CSV or write a PDF. JSON uses schema clams.journal-entries.v1; CSV/PDF receipts use clams.journal-entries-csv.v1 and clams.journal-entries-pdf.v1."#
)]
pub(crate) struct JournalEntriesArgs {
    #[command(flatten)]
    pub filters: super::journals::JournalFilters,
    #[doc = r" Optional comma-separated fiat currency codes (e.g. USD,EUR) to value BTC/L-BTC postings at each journal's timestamp."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = r" Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = r" Maximum posting rows returned in one display page, from 1 through 1000 (rounds up to complete journals)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with = "output")]
    pub limit: Option<u32>,
    #[doc = r" Timestamp sort order (asc or desc, default asc)."]
    #[arg(long, value_enum, default_value_t = super::journals::JournalOrderArg::Asc)]
    pub order: super::journals::JournalOrderArg,
    #[doc = r" Opaque continuation cursor returned as next by the preceding display page."]
    #[arg(long, value_name = "CURSOR", conflicts_with = "output")]
    pub cursor: Option<String>,
    #[doc = r" Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report holdings --by connection --fiat USD --json\n\nJSON schema: clams.holdings.v1 (CSV receipt: clams.holdings-csv.v1, PDF receipt: clams.holdings-pdf.v1). Run with --help for details.",
    after_long_help = r#"Examples:
  clams report holdings --by connection --fiat USD --json
  clams report holdings --as-of 2026-11-01 --lots --limit 50 --json
  clams report holdings --output holdings.csv
  clams report holdings --output holdings.pdf

Reads remaining Bitcoin/L-BTC acquisition lots at an inclusive cutoff (--as-of, defaulting to now) offline (pass --allow-stale to read the last published generation when stale).

--fiat defaults to the saved reporting currency and accepts comma-separated codes (e.g. USD,EUR). Uses the saved gains policy or --method to fold disposals; market value uses cached BTC-fiat rates at the cutoff hour (`rates sync`). Missing rates or unknown basis stay explicit.

Summary-first by default; pass --lots (or --limit N / --cursor CURSOR, default 50 per page, max 1000) to include individual acquisition lots, --by connection for per-connection custody, and --consolidate for cross-network tier summaries. JSON uses schema clams.holdings.v1 with per-network currencies."#
)]
pub(crate) struct HoldingsArgs {
    #[command(flatten)]
    pub selection: LotSelectionArgs,
    #[doc = r" Time zone of calendar days and periods when a gains-policy flag is passed: UTC, signed HH:MM or IANA name [default: UTC]."]
    #[arg(long, allow_hyphen_values = true, value_name = "ZONE")]
    pub tz: Option<String>,
    #[doc = "Fiat currency code(s) used for cost basis and cached market prices (comma-separated, e.g. USD,EUR)."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = "Inclusive RFC 3339 or YYYY-MM-DD cutoff; defaults to the current UTC time."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub as_of: Option<String>,
    #[doc = "Show the custody each connection holds at the cutoff."]
    #[arg(long, value_enum, value_name = "DIMENSION")]
    pub by: Option<HoldingsBy>,
    #[doc = "Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = "Include individual remaining acquisition lot rows in JSON and human output (paginated, 50 per page by default)."]
    #[arg(long, conflicts_with = "output")]
    pub lots: bool,
    #[doc = "Maximum remaining lot rows per network returned in one display page, from 1 through 1000 (implies --lots)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with = "output")]
    pub limit: Option<u32>,
    #[doc = "Opaque continuation cursor returned as next by the preceding display page (implies --lots)."]
    #[arg(long, value_name = "CURSOR", conflicts_with = "output")]
    pub cursor: Option<String>,
    #[doc = r" Consolidate compatible networks (e.g. bitcoin + liquid) into a tier summary alongside per-network sections."]
    #[arg(long)]
    pub consolidate: bool,
    #[doc = r" Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}

#[doc = r" Breakdown of remaining holdings custody."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum HoldingsBy {
    #[doc = r" The custody each connection holds."]
    Connection,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report balance-sheet --by connection --fiat USD --json\n\nJSON schema: clams.balance-sheet.v1 (CSV receipt: clams.balance-sheet-csv.v1, PDF receipt: clams.balance-sheet-pdf.v1). Run with --help for details.",
    after_long_help = r#"Examples:
  clams report balance-sheet --by connection --json
  clams report balance-sheet --as-of 2026-11-07 --fiat AUD,USD --json
  clams report balance-sheet --by-network
  clams report balance-sheet --from 2026-11-01 --as-of 2026-11-30T23:59:59Z --detail
  clams report balance-sheet --output balance-sheet.pdf --paper letter

Computes native-unit account balances and statement totals through inclusive --as-of (default: now) offline (pass --allow-stale to read the last published generation when stale). Compatible real-money networks (`bitcoin`, `liquid` and off-chain/fiat `unscoped`) are unified into one `mainnet` balance sheet by default while `testnet` and `regtest` remain separate. Pass --by-network for separate per-network sections or --network NAME to filter to one network. Supply --from for period activity without closing balances.

--fiat defaults to the saved reporting currency and accepts comma-separated codes (e.g. AUD,USD) to value BTC/L-BTC and supported fiat currencies at --as-of using cached rates (foreign fiats convert offline via BTC-<HOME> / BTC-<ASSET>). Pass --by connection or --by instrument for per-wallet/channel breakdowns, and --detail for lifetime debits/credits and income/expense breakdown (for a compact wallet summary, see `clams balances`).

Filters (--account by UUID/key/label, --connection, --asset) restrict counted postings. JSON uses schema clams.balance-sheet.v1; --output writes CSV or PDF."#
)]
pub(crate) struct BalanceSheetArgs {
    #[doc = r" Select one retained source network (e.g. bitcoin, liquid, unscoped, regtest)."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[command(flatten)]
    pub postings: PostingFilters,
    #[doc = r" Optional inclusive RFC 3339 or YYYY-MM-DD period start for period activity / P&L; omitted sums from inception."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = r" Inclusive RFC 3339 or YYYY-MM-DD report cutoff; defaults to the current UTC time."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub as_of: Option<String>,
    #[doc = r" Show each connection's or instrument's direct contribution to each account and asset balance."]
    #[arg(long, value_enum, value_name = "DIMENSION")]
    pub by: Option<BalanceBy>,
    #[doc = r" Include lifetime debits, credits, opening balances and the income and expense breakdown behind unclosed earnings."]
    #[arg(long)]
    pub detail: bool,
    #[doc = r" Optional comma-separated fiat currency codes (e.g. AUD,USD) to value balances at --as-of; defaults to the book's home currency."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = r" Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = r" Keep each retained source network (bitcoin, liquid, unscoped, etc.) in its own section instead of unifying mainnet."]
    #[arg(long)]
    pub by_network: bool,
    #[doc = r" Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}
