#![doc = "Selections for offline Lightning operating profit and capital reports."]

use crate::args::Args;

use super::BtcDisplayUnit;

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report lightning-pnl \"My node\" --channels --json\n\nJSON schema: clams.lightning-pnl.v1 (fleet: clams.lightning-pnl-all.v1, PDF: clams.lightning-pnl-pdf.v1). Run with --help for details.",
    after_long_help = r#"Examples:
  clams report lightning-pnl --json
  clams report lightning-pnl "My node" --from 2026-01-01 --to 2027-01-01 --channels
  clams report lightning-pnl "My node" --channels --output node.pdf

Computes exact Lightning operating profit, time-weighted capital and annualized yield (365.25 days) in satoshis offline (pass --allow-stale to read the last published generation when stale). Omit CONNECTION to aggregate across all Lightning nodes (schema clams.lightning-pnl-all.v1) or pass a connection UUID/label for one node (schema clams.lightning-pnl.v1).

Period is half-open [--from, --to), defaulting to the node's recorded activity. Saved profitability choices (`connection policy set`) classify fee buckets and capital at report time without reprocessing. Pass --channels for per-channel breakdown, --detail for all fee buckets, and --output FILE for PDF output."#
)]
pub(crate) struct LightningPnlArgs {
    #[doc = "Registered Lightning connection UUID or label; omit to aggregate across all Lightning nodes."]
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
    #[doc = "Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub output: super::PdfOutputArgs,
}
