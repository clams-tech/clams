#![doc = "Arguments for the directed fund-flows report."]

use clap::Args;

use super::BtcDisplayUnit;

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams report flows --json
  clams report flows --from 2026-11-01 --to 2026-11-30T23:59:59Z --network bitcoin --json
  clams report flows --connection "Treasury Lightning (LND)" --btc-unit btc
  clams report flows --asset BTC --json

Reads a fresh accepted journal generation offline without modifying the book. Computes exact directed fund flows per source network over the inclusive window [--from, --to]:

  - external_inflows: net income flows from income accounts into each owned connection
  - internal_transfers: paired wallet-to-wallet movements (`onchain`, `lightning`, `linked`, `user_link`) with exact transfer count and principal amount
  - external_outflows: net expense and fee outflows from each owned connection to expense accounts
  - unmatched_clearing: any internal clearing or multi-party movement whose counterpart is missing, excluded, outside the window or ambiguous

--from and --to accept RFC 3339 timestamps with timezones or YYYY-MM-DD dates (00:00:00 UTC). Omitted --from includes all history through --to; omitted --to defaults to the current UTC time. Reversed ranges are rejected.

--network restricts output to one retained source network. --connection (UUID or case-sensitive exact label) keeps external flows on that connection and internal transfers departing from or arriving at it. --asset (code or UUID) keeps flows in that asset. Pass --btc-unit btc to format satoshi-denominated Bitcoin quantities in whole BTC in human output (default: sat); JSON and --plain preserve exact native units.

JSON uses schema clams.flows.v1 with range, networks, provenance, issues and next_command. Results go to stdout; errors go to stderr. Exit 0 means a report was produced, including incomplete coverage or unmatched clearing rows; exit 1 means invalid input, missing book or unavailable/stale journals; exit 2 means invalid command arguments."#)]
pub(crate) struct FlowsArgs {
    #[doc = "Optional inclusive RFC 3339 or YYYY-MM-DD period start; omitted includes all history through --to."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Inclusive RFC 3339 or YYYY-MM-DD period end; defaults to the current UTC time."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Select one retained source network; omitted reports each network separately."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[doc = "Filter external flows to this connection and internal transfers touching it (UUID or exact label)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Filter flows to one asset by exact code (BTC) or UUID."]
    #[arg(long, value_name = "CODE_OR_UUID")]
    pub asset: Option<String>,
    #[doc = "Display unit for Bitcoin quantities in human output (default: sat)."]
    #[arg(long, value_enum, value_name = "UNIT", default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
}
