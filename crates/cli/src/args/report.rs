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

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams report realized-gains
  clams report realized-gains --btc-unit btc
  clams report realized-gains --fiat AUD --method average-cost --json
  clams report realized-gains --from 2026-07-01T00:00:00Z --to 2027-07-01T00:00:00Z
  clams report realized-gains --output gains.csv --json
  clams report realized-gains --output -
  clams report realized-gains --output gains.pdf --paper letter
  clams report realized-gains --method average-cost --match same-day --match days-after:30
  clams report realized-gains --method fifo --loss-deferral 30:30 --replacement-held window-end
  clams report realized-gains --method specific-identification --undesignated hifo --scope custody
  clams report realized-gains --method periodic-average --period year --tz +09:00

Reads a fresh accepted journal generation in an existing book. Use setup to initialize a missing book, then journals process to build or refresh journals. This command does not sync connections, process journals or fetch exchange rates.

Bitcoin is selected automatically. --fiat defaults to the reporting currency selected by setup and selects an already registered native-fiat asset in currency units at precision 2. It never creates a missing currency. BTC quantities are satoshis at precision 3; cost, net proceeds and gains are in the selected fiat currency.

--from is inclusive and --to is exclusive, by disposal recognition time. Omitted bounds are unbounded. Bounds accept RFC 3339 timestamps with timezones or YYYY-MM-DD dates (00:00:00 UTC); reversed ranges are rejected. The report always uses the whole supporting history to establish acquisition basis, including acquisitions before --from. Bitcoin and Liquid networks keep separate lot pools. A bound peg is a trade valued at the Liquid confirmation price. Each leg keeps its own confirmation time; the received asset gets a new basis and acquisition date.

A matching manual source-event rate set by metadata set --rate takes precedence for acquisition basis and principal disposal proceeds. Bitcoin fee disposals retain their cached-rate valuation. Without an override, purchases use their recorded fiat cost including fiat fees; sales use recorded net fiat proceeds. Other acquisitions and disposals use historical cached BTC-fiat rates. Run rates sync to populate that cache. Missing or stale rates, unfunded history and unknown basis remain explicit. Bitcoin fees have separate disposal rows with unresolved gain treatment; no tax treatment is assumed. If disposals lack a usable rate, next_command names the rate sync for the selected fiat. An incomplete report may exit successfully, so read its overall status as well as row statuses and known subtotals.

JSON and CSV distinguish acquisition_lot_id/disposal_lot_id from retained source event IDs accepted by metadata set and metadata clear. Matching manual prices affect basis and principal proceeds; inspect them with journals get. Source notes and owned Bitcoin posting connection details come from the report snapshot. An unfunded synthetic acquisition has no source event; its unknown-basis evidence explains the gap. Connection provenance describes source postings, not the custodian from which an economic lot was selected.

Without --output, displays a human table or JSON with schema clams.realized-gains.v1; --plain prints the same fields as key/value lines with exact amounts. Display output returns up to --limit disposal rows per network per page (default 200, max 1000) and emits a next continuation cursor when more rows remain; pass next unchanged to --cursor with the same selection, or pass --summary-only to omit rows. Human and PDF output begin each network with a top Summary (disposal count, disposed quantity, known cost basis, proceeds, realized gain, percentage return when basis is positive, fee cost and any disallowed loss) followed by the Disposals table with a Known total row, omit Status and Settlement table columns when every row is complete or final (summarizing Settlement in the header), and accept --btc-unit to format quantities (default: sat; JSON, --plain and CSV retain exact satoshis). --output FILE writes CSV by atomic replacement, preserving existing output at preserved_previous in its receipt. --output - sends CSV to stdout and the receipt to stderr; --json formats that receipt as clams.realized-gains-csv.v1 rather than turning CSV into JSON, and --plain prints the receipt fields. CSV contains selected lot rows only; keep its receipt for the overall report status, per-network totals and generation. Output and scan limits apply; narrow the disposal period if a limit is reached.

The gains policy decides each disposal's cost. --method fifo, lifo, hifo or lofo selects lots in that order. average-cost costs each disposal at the average cost of one pooled position per location: the pool, or under --scope custody each custody, whose transfers move quantity and cost pro rata. Its rows name no acquisition: each leg has at most one known-basis row and one unknown-basis row, whose unknown-basis evidence is that of the earliest unknown-basis lot still held, and acquisition_lot_id, acquisition_at and the other acquisition fields are null in JSON and empty in CSV and the human table, with no holding period. specific-identification consumes the lots saved with designation set and uses --undesignated (default fifo) for other disposals; a designation that cannot apply stops the report with an error and is never replaced. tax-optimized, which needs --long-term THRESHOLD (more-than: or at-least: followed by a number of days, months or years such as more-than:1y or at-least:12m), takes for each disposal with known proceeds the lots that minimize tax at its price: short-term losses, then long-term losses, long-term gains and short-term gains, each class largest loss or smallest gain per unit first, then unknown-basis lots; a lot is long-term once its holding meets the threshold in --tz calendar dates. A disposal with unknown proceeds takes the highest unit cost first, as hifo. periodic-average costs every disposal of a --period (default year) at the period's total average: opening cost plus the period's acquisitions over opening quantity plus acquisitions. portfolio-proportional (France, form 2086) costs each disposal as the remaining portfolio cost times its gross price before fees over the portfolio's value at the stored rate for its hour; without a usable rate the cost is unknown, never zero. Both cost each leg in one pooled row that names no acquisition. Under portfolio-proportional fees reduce only a disposal's proceeds: a fee leg, attached or alone, is never a cession of its own, so it is one row of zero cost and zero proceeds, and a lone fee's value is still reported as fee_cost. The portfolio's value must include every digital asset held, and Clams values only Bitcoin: from the first disposal at which an owned account holds another digital asset (a registered native or token asset that is not Bitcoin-denominated), that disposal's cost and every later one are unknown and a review issue names its journal. --scope custody consumes only lots held by the spending custody (lot methods, specific-identification and tax-optimized only). Each --match rule matches acquisitions before the method, in the order given: same-day matches the disposal's calendar day, whose acquisitions and disposals each count as one averaged transaction, and days-after:N and days-before:N the N following or preceding days (pool scope and lot methods only); with average-cost, rule rows name their acquisitions and only the rest is pooled. --loss-deferral BEFORE:AFTER disallows a loss on units replaced from BEFORE days before to AFTER days after the disposal, adds it to the replacements' basis, earliest replacements first, and with --holding-period inherited also moves their acquisition time earlier by the time the replaced units were held; --replacement-held window-end also limits replacements to the holdings at the window's end. With average-cost, loss deferral follows Canada's superficial loss on the adjusted cost base: of a disposal's loss L it disallows L x min(S, P, B) / S, where S is the quantity disposed, P the quantity acquired in the window and B the holdings at the window's end (only with --replacement-held window-end), and adds it to the pooled position's cost instead of to any acquisition. Calendar days and periods use --tz (default UTC): UTC, a signed HH:MM fixed offset such as +09:00, or an IANA zone name such as Europe/London, whose daylight-saving changes move each day's boundaries. Matching rules and loss deferral cannot be combined. Without --method or a building-block flag the policies saved by settings set --method apply, each from its --effective-from instant, else the saved lot method or fifo; --method or a building-block flag applies one policy to the whole history, and building-block flags without --method use the saved lot method or fifo. With several saved policies each event is settled under the one in force at it, and each row's cost_method is that policy's method; settings set --help explains how windows close and lots carry over at each change.

A disposal whose window or period has not closed in the data is provisional: its row has settlement provisional, the network counts it in provisional_disposals and the report is incomplete. JSON adds gains_policies (as settings get lists them), range ({from, to, endpoints_inclusive}), provisional_disposals and disallowed_loss ({value, precision}) to each network and quantity ({value, precision}), signed gain ({kind, amount}), structured rate ({status, disposal_at, rate, age_hours}), cost_method, settlement, matched_by (method, designation, rule:RULE or pool), basis_adjustment (a disallowed loss carried into the row's basis), disallowed_loss and designated_at (when the matching designation was recorded, null unless matched_by is designation) to each row; CSV adds the same row columns.

A saved designation that the report does not apply, because no disposal with its lot and leg occurs in the reported networks or because the cost method is not specific-identification, is a warning, not an error: a line after the status banner names its disposal lot and leg, and JSON lists it in each network's unused_designations with disposal_lot_id, leg, reason (no_disposal or method) and message.

--output FILE.pdf (or --format pdf / --paper SIZE) writes the report as a PDF on A4 pages, or US Letter with --paper letter, by atomic replacement with the same receipt and preserved_previous; --json formats that receipt as clams.realized-gains-pdf.v1. The PDF shows the report's parameters, status, coverage and issues as text and its rows as tables with the human output's columns and values. Each network has its status banner, unused-designation warnings, period, fiat, cost method, disposal rows and known totals. It holds only text, tables and rules in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols; unsupported characters are refused. --output - --format pdf sends the PDF to stdout and is refused when stdout is a terminal.

Invalid flags exit 2. Invalid values or combinations, invalid designations, missing books or currencies, stale journals and output failures exit 1, with errors on stderr.
"#)]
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
    #[doc = r" Maximum disposal rows per network returned in one display page (default 200, max 1000)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with_all = ["summary_only", "output"])]
    pub limit: Option<u32>,
    #[doc = r" Opaque continuation cursor returned as next by the preceding display page."]
    #[arg(long, value_name = "CURSOR", conflicts_with_all = ["summary_only", "output"])]
    pub cursor: Option<String>,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams report journal-entries
  clams report journal-entries --btc-unit btc
  clams report journal-entries --from 2026-11-01T00:00:00Z --to 2026-11-02T00:00:00Z --json
  clams report journal-entries --tag business --tag reviewed --json
  clams report journal-entries --connection "My node" --kind lightning.send --note-contains invoice
  clams report journal-entries --output journals.csv
  clams report journal-entries --output - --json
  clams report journal-entries --output journals.pdf

Reads a fresh accepted journal generation in an existing book. Use setup to initialize a missing book, then journals process to build or refresh its journals. This command does not sync connections or process journals.

Ranges include --from and exclude --to. Omitted bounds are unbounded; bounds accept RFC 3339 timestamps with a timezone or YYYY-MM-DD dates (00:00:00 UTC). The one-day example includes November 1 and stops before November 2. A reversed range is rejected. --connection, --account, --kind, --asset, --tag and --note-contains select whole journals exactly as journals list does: a posting from the connection, an effective posting account, the exact journal kind, a posting in any supplied asset, every supplied source-event tag and a case-insensitive note substring. All postings of a selected journal stay together.

Amounts use the exact native asset unit and precision from the catalogue. Pass --btc-unit btc to format satoshi-denominated Bitcoin postings and totals in whole BTC in human and PDF output (default: sat); JSON, --plain and CSV always retain exact catalogue native units. Human and PDF output show a top per-asset Debit/Credit Summary table before the Entries table and separate consecutive journals visually. JSON and CSV posting rows include event_id, the retained source event ID accepted by metadata set and metadata clear. Journals from the same event share its note and tags. CSV leaves event_id empty when no retained origin is available; it never substitutes a journal ID.

Without --output, displays human text or JSON with schema clams.journal-entries.v1, range, rows, status, coverage, provenance and issues; --plain prints the same fields as key/value lines. Display size is bounded: narrow the range or use --output for large reports. CSV also has output and scan limits and includes posting, report, issue and summary records distinguished by record_type.

--output FILE writes CSV and prints a status receipt. An existing destination is preserved at the receipt's preserved_previous path before replacement. --output - sends CSV to stdout and the status to stderr without preserving a temporary backup. --json formats the status receipt as clams.journal-entries-csv.v1; it does not turn CSV into JSON. Other errors go to stderr.

--output FILE.pdf (or --format pdf / --paper SIZE) writes the report as a PDF on A4 pages, or US Letter with --paper letter, by atomic replacement with the same receipt and preserved_previous; --json formats that receipt as clams.journal-entries-pdf.v1. The PDF shows the report's parameters, status, coverage and issues as text and its rows as tables with the human output's columns and values. To fit a page its posting table shows time, journal, account, connection and instrument labels, asset, side, amount, role, tags, note and network, without account, connection, line, posting and asset IDs; use CSV for every ID. The PDF has the display bounds. It holds only text, tables and rules in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols; unsupported characters are refused. --output - --format pdf sends the PDF to stdout and is refused when stdout is a terminal.

Exit 0 means the report was produced, including incomplete or unknown status; inspect status and coverage. Exit 1 means invalid input, a missing book, an unavailable/stale generation, an output failure or exceeded report limits. Exit 2 means invalid command arguments."#)]
pub(crate) struct JournalEntriesArgs {
    #[command(flatten)]
    pub filters: super::journals::JournalFilters,
    #[doc = r" Optional comma-separated fiat currency codes (e.g. USD,EUR) to value BTC/L-BTC postings at each journal's timestamp."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = r" Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = r" Maximum posting rows returned in one display page, from 1 through 1000."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with = "output")]
    pub limit: Option<u32>,
    #[doc = r" Opaque continuation cursor returned as next by the preceding display page."]
    #[arg(long, value_name = "CURSOR", conflicts_with = "output")]
    pub cursor: Option<String>,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams report holdings
  clams report holdings --btc-unit btc
  clams report holdings --fiat EUR --json
  clams report holdings --as-of 2026-11-01T00:00:00Z --network bitcoin --method lifo
  clams report holdings --output holdings.csv
  clams report holdings --output - --json
  clams report holdings --by connection --json
  clams report holdings --lots --limit 100 --json
  clams report holdings --output holdings.pdf

Reads Bitcoin acquisition lots remaining at an inclusive cutoff in an existing book. Use setup to initialize a book and journals process to build or refresh its journals. BTC is selected automatically. --fiat defaults to the reporting currency selected by setup and works with any registered fiat asset or any fiat currency whose rates have been synced via `rates sync`. This read never creates a book or asset.

--as-of defaults to the current UTC time. Explicit values accept RFC 3339 timestamps with a timezone or YYYY-MM-DD dates (00:00:00 UTC). Cached rate hours support 2009-01-01 through 2100-01-01. The resolved cutoff is printed in every network section. Without --network, each lot pool has its own holdings and totals. L-BTC stays in its Liquid network pool. A bound peg uses the Liquid confirmation price for both legs. The received asset gets that value as its basis and its own confirmation time as its acquisition date.

--method and the gains-policy building-block flags choose how disposals consume acquisition lots, matching realized-gains and settings set (fifo, lifo, hifo, lofo, average-cost, specific-identification, periodic-average, portfolio-proportional or tax-optimized). An explicit --method or building-block flag overrides the saved settings choice; without either, the saved policy or FIFO is used. A matching manual source-event rate set by metadata set --rate takes precedence for acquisition basis. Without an override, trade acquisition cost includes its own fiat leg and fees; other acquisitions use cached historical rates. Missing costs stay unknown.

Market value and unrealized gain use only a cached BTC-to-fiat rate whose coverage includes the cutoff hour. A missing or stale rate leaves market values unpriced; future rates are never substituted. When the price is missing or stale, next_command names the rate sync for the selected fiat. This command never contacts a server. Unknown cost basis and incomplete history remain explicit even when a market price is available.

Human and PDF output show a top Summary (quantities with BTC equivalent alongside satoshis or in whole BTC with --btc-unit btc, cost basis, market value, unrealized gain and percentage return when basis is positive), omitting zero diagnostic lines such as History gaps, In transit and Unknown cost basis. Display output is summary-first by default: individual acquisition lot rows are omitted unless --lots (or --limit N / --cursor CURSOR) is passed, which paginates up to 200 lots per page by default. --json emits schema clams.holdings.v1 with network sections, fiat, cutoff, status, coverage, market_rate, valuation, total_rows, rows, connections (with connection_label), totals, next and next_command in exact native satoshis. --plain prints the same fields as key/value lines with numbered array elements (networks.0.totals.quantity.value). Market-rate status is found, stale or missing; unavailable values are null. Status describes history, so inspect unknown_basis_quantity and market_rate separately. Results go to stdout; errors go to stderr.

--output FILE writes CSV by atomic replacement and prints a receipt; an existing destination is preserved at the receipt's preserved_previous path. --output - sends CSV to stdout and the receipt to stderr; --json formats that receipt as clams.holdings-csv.v1. CSV has one lot record per remaining lot and one total record per network (record_type), each repeating network, fiat, cutoff_utc, status, coverage, selection_policy, market_rate_status and market_price. Amounts are exact decimals; a blank field means unavailable or not applicable (unknown cost basis, unpriced value, unknown gain), never zero. Losses are negative.

--by connection adds the custody each connection holds at the cutoff (in transit excluded): connections in JSON, a Custody by connection table in human output and connection records (record_type connection, with connection_id and quantity_sats) in CSV. Per-channel and per-account positions are in report balance-sheet --by instrument.

--output FILE.pdf (or --format pdf / --paper SIZE) writes the report as a PDF on A4 pages, or US Letter with --paper letter, by atomic replacement with the same receipt and preserved_previous; --json formats that receipt as clams.holdings-pdf.v1. The PDF shows the report's parameters, status, coverage and issues as text and its rows as tables with the human output's columns and values. It holds only text, tables and rules in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols; unsupported characters are refused. --output - --format pdf sends the PDF to stdout and is refused when stdout is a terminal.

Exit 0 means the report was produced, including incomplete history, unknown basis or unpriced holdings. Exit 1 means invalid input, missing or incompatible catalogue data, missing/stale journals, report limits or a storage failure. Exit 2 means invalid command arguments."#)]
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
    #[doc = "Include individual remaining acquisition lot rows in JSON and human output (paginated, 200 per page by default)."]
    #[arg(long, conflicts_with = "output")]
    pub lots: bool,
    #[doc = "Maximum remaining lot rows per network returned in one display page, from 1 through 1000 (implies --lots)."]
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N", conflicts_with = "output")]
    pub limit: Option<u32>,
    #[doc = "Opaque continuation cursor returned as next by the preceding display page (implies --lots)."]
    #[arg(long, value_name = "CURSOR", conflicts_with = "output")]
    pub cursor: Option<String>,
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
#[command(after_help = r#"Examples:
  clams report balance-sheet
  clams report balance-sheet --btc-unit btc
  clams report balance-sheet --detail
  clams report balance-sheet --as-of 2026-11-07T00:00:00Z --json
  clams report balance-sheet --from 2026-11-01 --as-of 2026-11-30T23:59:59Z --by connection --detail --json
  clams report balance-sheet --by connection
  clams report balance-sheet --by instrument --json
  clams report balance-sheet --connection "My node" --asset BTC --json
  clams report balance-sheet --output balance-sheet.csv
  clams report balance-sheet --output - --json
  clams report balance-sheet --output balance-sheet.pdf --paper letter

Reads a fresh accepted journal generation in an existing book. Use setup to initialize a missing book, then journals process to build or refresh its journals. This command does not sync connections or process journals.

Assumes a zero opening balance before the recorded history unless --from is given. When --from is supplied, only journals in the inclusive period [from, as_of] are summed and opening balances remain explicitly unknown, producing a period activity / P&L statement across income, expense, fee and wallet accounts without closing balances. Missing source coverage and unresolved accounting issues still make the report incomplete. --as-of defaults to the current UTC time; the resolved inclusive cutoff is printed in human output and each JSON network's as_of field. Explicit bounds accept RFC 3339 timestamps with a timezone or YYYY-MM-DD dates (00:00:00 UTC).

--account (UUID or exact label, with its descendants), --connection and --asset restrict which postings count toward every row and total; omitted filters keep all postings. Restricted totals describe only the selected postings, so they need not balance.

Reports native asset units from the saved catalogue, separately for each network. It does not convert balances into a reporting currency. Human and PDF output show a standard balance sheet by default: a Summary table (Assets, Liabilities, Total Equity, and Residual when non-zero) followed by Assets, Liabilities and Equity sections with Unclosed Earnings rolled up under Equity and Currency Trading shown in Equity. Up to four assets appear side-by-side as columns; five or more assets split into per-asset tables. Pass --detail to include lifetime Debits, Credits, Opening (when non-inception) and the Income and Expenses breakdown behind Unclosed Earnings. Pass --btc-unit btc to format satoshi-denominated Bitcoin assets in whole BTC in human and PDF output (default: sat); JSON and CSV always retain exact catalogue native units. --by connection adds each connection's direct contribution beneath its account and asset; --by instrument splits it further into each wallet, node wallet, channel (by funding outpoint), managed account or unattributed position. Direct, subtree and breakdown amounts are overlapping views; do not add them together.

Results go to stdout; errors go to stderr. JSON uses schema clams.balance-sheet.v1 with selection, networks, provenance and issues. Each network includes as_of, status, coverage, origin, accounts and totals (assets, liabilities, equity, unclosed_earnings, total_equity, total_liabilities_and_equity and residual). --plain prints the same fields as key/value lines.

--output FILE writes CSV by atomic replacement and prints a receipt; an existing destination is preserved at the receipt's preserved_previous path. --output - sends CSV to stdout and the receipt to stderr; --json formats that receipt as clams.balance-sheet-csv.v1. CSV record_type is account or total. Account records carry view direct, subtree, connection (with --by connection) or instrument (with --by instrument, filling instrument_kind, instrument_id and instrument_label); total records carry view assets, liabilities, equity, unclosed_earnings, total_equity, total_liabilities_and_equity or residual. Amounts are exact native decimals. A blank opening means unknown, a blank side means a zero net, and absent direct rows stay absent.

--output FILE.pdf (or --format pdf / --paper SIZE) writes the report as a PDF on A4 pages, or US Letter with --paper letter, by atomic replacement with the same receipt and preserved_previous; --json formats that receipt as clams.balance-sheet-pdf.v1. The PDF shows the report's parameters, status, coverage, summary, statement sections and issues with the human output's columns and values (respecting --detail and --btc-unit). It holds only text, tables and rules in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols; unsupported characters are refused. --output - --format pdf sends the PDF to stdout and is refused when stdout is a terminal.

Exit 0 means a report was produced, including incomplete or unknown status; inspect status and coverage. Exit 1 means invalid input, a missing book or an unavailable/stale generation. Exit 2 means invalid command arguments."#)]
pub(crate) struct BalanceSheetArgs {
    #[doc = r" Select one retained source network; omitted reports each network separately."]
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
    #[doc = r" Optional comma-separated fiat currency codes (e.g. USD,EUR) to value BTC/L-BTC balances at --as-of."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = r" Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[command(flatten)]
    pub output: ReportOutputArgs,
}
