#![doc = "Arguments for the directed fund-flows report."]

use clap::Args;

use super::{BtcDisplayUnit, HistoryInterval};

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report flows --from 2026-01-01 --interval month --fiat USD --json\n\nJSON schema: clams.flows.v1. Run with --help for details.",
    after_long_help = r#"Examples:
  clams report flows --json
  clams report flows --from 2026-01-01 --to 2026-12-31 --interval month --fiat USD,EUR --json
  clams report flows --connection "Treasury Lightning (LND)" --btc-unit btc

Computes directed fund flows per network over inclusive [--from, --to] offline (pass --allow-stale to read the last published generation when stale): external_inflows, internal_transfers (`onchain`, `lightning`, `linked`, `user_link`), external_outflows and unmatched_clearing.

Pass --interval with --tz for periodic buckets nested under each network, --fiat (defaults to saved reporting currency) for cached-rate valuations, and --consolidate for cross-network tier summaries. JSON uses schema clams.flows.v1."#
)]
pub(crate) struct FlowsArgs {
    #[doc = "Optional inclusive RFC 3339 or YYYY-MM-DD period start; omitted includes all history through --to."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Inclusive RFC 3339 or YYYY-MM-DD period end; defaults to the current UTC time."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Optional calendar bucket size for periodic fund-flow breakdowns."]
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
    #[doc = "Optional fiat currency code(s) for flow valuations (comma-separated, e.g. USD,EUR)."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = "Select one retained source network; omitted reports each network separately."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[doc = "Filter external flows to this connection and internal transfers touching it (UUID or exact label)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Filter flows to one asset by exact code (BTC) or UUID."]
    #[arg(long, value_name = "CODE_OR_UUID")]
    pub asset: Option<String>,
    #[doc = "Consolidate compatible networks (e.g. bitcoin + liquid) into a tier summary alongside per-network sections."]
    #[arg(long)]
    pub consolidate: bool,
    #[doc = "Display unit for Bitcoin quantities in human output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = "Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
}
