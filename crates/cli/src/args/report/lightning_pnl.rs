#![doc = "Selections for offline Lightning operating profit and capital reports."]

use crate::args::Args;

use super::BtcDisplayUnit;

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams report lightning-pnl
  clams report lightning-pnl --from 2026-01-01T00:00:00Z --to 2027-01-01T00:00:00Z --json
  clams report lightning-pnl "My node" --from 2026-01-01T00:00:00Z --to 2027-01-01T00:00:00Z
  clams report lightning-pnl "My node" --btc-unit btc
  clams report lightning-pnl "My node" --channels
  clams report lightning-pnl "My node" --channels --detail --output node.pdf

Reads an existing book and a fresh journal generation offline. Omit CONNECTION to aggregate across every active Lightning connection (schema clams.lightning-pnl-all.v1), or pass one Lightning connection UUID or exact label for a single-node report (schema clams.lightning-pnl.v1). --from is inclusive and --to exclusive; earlier journals establish capital. An omitted --from starts at the connection's first journal and an omitted --to ends just after its last journal, so the default period is the node's whole recorded activity; the resolved bounds are reported in range ({from, to, endpoints_inclusive: false}). A connection without journals needs both bounds. Amounts are satoshis with millisatoshi precision; JSON and --plain preserve exact unrounded {value, precision} amounts, tagged operating results ({kind, amount}), exact average_capital ({numerator, denominator}) and exact annualized_yield_percent ({sign, numerator, denominator}), while human and PDF output round average capital to three decimal places (or eight in BTC) and yield to eight, with no negative zero. Annualized yield uses 365.25 days.

Use connection policy set to save lightning_profitability. Its fees map selects operating, ordinary_payment or out_of_scope by activity, for example {"lightning.send":"operating"}. Its capital choice is owned_operating_capital or outside_operating_capital. Rebalance fees default to liquidity costs, channel open/close, HTLC resolution and penalty mining fees to lifecycle costs, and ordinary payment fees stay outside operating profit. Saved fee choices override these defaults. Without a saved capital choice, time-weighted Lightning balances and channel claims are operating capital. An unknown opening is never zero. Saved profitability choices are read at report time; they do not require journals process. Effective account decisions and exclusions apply. Ordinary-payment and out-of-scope fees stay outside operating profit. Net result and yield are unavailable when their supporting coverage is incomplete. Lifecycle fee candidates paid on another connection are disclosed separately without blanking the known node net; their attribution still prevents a definitive yield. LND capital tolerates a negative balance of at most 0.999 satoshi as zero for integration; other negative balances are errors.

Human and PDF output format amounts with thousands separators, hide zero diagnostic fee buckets and show --channels as a compact comparison table by default. Pass --detail to include every fee bucket and full per-channel breakdowns. Pass --btc-unit btc to format Bitcoin amounts in whole BTC in human and PDF output (default: sat); JSON and --plain always retain exact satoshis.

--channels uses native HTLCs, channel movements and explicit lifecycle transaction references. Ambiguous costs remain unattributed; missing channel capital makes its yield unavailable. No equal or proportional fee allocation is inferred.

--output FILE writes the report as a PDF on A4 pages, or US Letter with --paper letter, by atomic replacement and prints a receipt (destination, preserved_previous, file_bytes); an existing destination is preserved at its preserved_previous path. --json formats that receipt as clams.lightning-pnl-pdf.v1. The PDF shows the report's parameters, status, coverage and issues as text and its rows as tables with the human output's columns and values. This report supports PDF output only (omitting --format defaults to pdf; --format csv and .csv paths are refused). It holds only text, tables and rules in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols; unsupported characters are refused. --output - sends the PDF to stdout and is refused when stdout is a terminal.

Prints a human table or JSON with schema clams.lightning-pnl.v1 to stdout; --plain prints the JSON fields as key/value lines (node.net_result.amount.value). --output FILE writes PDF output (.csv paths are refused). Errors go to stderr. Exit 0 includes reports with explicit unknowns, 1 means invalid selections or unavailable data, and 2 means invalid arguments. No provider or rate service is contacted.
"#)]
pub(crate) struct LightningPnlArgs {
    #[doc = "Registered Lightning connection UUID or exact label; omit to aggregate across all Lightning nodes."]
    #[arg(value_name = "CONNECTION")]
    pub connection: Option<String>,
    #[doc = "Inclusive RFC 3339 or YYYY-MM-DD start; defaults to the connection's first journal."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Exclusive RFC 3339 or YYYY-MM-DD end; defaults to just after the connection's last journal."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Include channel income, costs, capital and yield, with an explicit unattributed remainder."]
    #[arg(long)]
    pub channels: bool,
    #[doc = "Include zero diagnostic fee buckets and full per-channel tables when combined with --channels."]
    #[arg(long)]
    pub detail: bool,
    #[doc = "Display unit for Bitcoin quantities in human and PDF output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[command(flatten)]
    pub output: super::PdfOutputArgs,
}
