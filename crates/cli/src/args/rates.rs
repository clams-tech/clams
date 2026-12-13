#![doc = r" Arguments of the rates commands."]

use super::{Args, Subcommand};

#[derive(Subcommand)]
pub(crate) enum RatesCommand {
    #[doc = "List the BTC-to-fiat pairs present in the local rate cache."]
    List(PairListArgs),
    #[doc = "Browse cached prices in a time range, optionally averaged by UTC day."]
    Range(RateRangeArgs),
    #[doc = r" Download exchange rates beyond local coverage from the rate server."]
    Sync(SyncRatesArgs),
    #[doc = r" Get a cached BTC-to-fiat rate and coverage without contacting a server."]
    Get(GetRatesArgs),
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams rates list --json\n\nLists all distinct cached pairs offline in lexical order. JSON uses schema clams.rates-list.v1 with items. No book or cache is created. Results go to stdout and errors to stderr; exit 0 includes an empty cache, 1 means storage failure, and 2 means invalid arguments."
)]
pub(crate) struct PairListArgs {}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams rates range --fiat USD --from 2024-01-01 --to 2024-01-03 --daily --json\n\nReads only cached observations in the half-open range [from, to). Bounds accept RFC 3339 UTC-hour timestamps, YYYY-MM-DD dates (00:00 UTC), or decimal Unix seconds on UTC hour boundaries from 2009-01-01 through 2100-01-01, as for rates get --at. --fiat defaults to the setup currency. No network access or price filling occurs.\n\n--daily computes the arithmetic mean of observed prices per UTC calendar day, counting each observation once. Missing hours stay absent; boundary days use only observations inside the range. Daily rows include day (YYYY-MM-DD), price, samples and stated sources, without claiming full-day coverage. Hourly rows include hour (RFC 3339 UTC), price, source and granularity. Decimal division rounds to representable precision. Daily pages span at most --limit UTC calendar days, including empty days, and complete their last day within the requested range.\n\nJSON uses schema clams.rates-range.v1 with pair, daily, items and next. Pass the opaque next token to --cursor with the same fiat, bounds and daily choice; an empty daily page can still have a continuation. The cache can change between invocations. Results go to stdout and errors to stderr; exit 0 includes empty ranges, 1 means invalid values or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct RateRangeArgs {
    #[doc = "Quote currency; omitted uses the setup reporting currency."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "Inclusive lower bound: RFC 3339 UTC-hour timestamp, YYYY-MM-DD date, or Unix seconds."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: String,
    #[doc = "Exclusive upper bound: RFC 3339 UTC-hour timestamp, YYYY-MM-DD date, or Unix seconds."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: String,
    #[doc = "Average the observed prices per UTC day, with sample counts."]
    #[arg(long)]
    pub daily: bool,
    #[doc = "Maximum hourly observations or UTC calendar days per daily window, from 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub limit: u32,
    #[doc = "Opaque continuation cursor returned as next; keep the same selection."]
    #[arg(long, value_name = "CURSOR")]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams rates sync
  clams rates sync --fiat USD,EUR --json
  clams rates sync --server http://127.0.0.1:8080 --fiat USD

Uses the public Clams rate server unless --server overrides it. No login is required. When --fiat is omitted, syncs the reporting currency selected by setup plus every supported fiat currency in the book's catalogue; supply one or more distinct 3-letter fiat codes (any 3 uppercase ASCII letters other than BTC) to override. Each code selects a BTC-to-fiat pair.

Downloads bulk archives and recent data beyond locally stored coverage for the selected pairs. Already stored rates remain available offline. Requests depend on currency selection, stored coverage and the current UTC hour, never wallet transactions. Each request has a 60-second timeout and a 64 MiB archive or 1 MiB recent-response limit.

Endpoint and currency inputs are validated before progress output or opening the book. Requires an existing book; a missing book fails with exit 1 and is not created. Results go to stdout; validation and storage errors go to stderr. Network failures remain in the JSON receipt on stdout with has_failures=true, and successful downloads remain stored.

Exit 0 means no fetch failed, including when no new data was needed. Exit 1 means any fetch failed or input/storage validation failed. Exit 2 means invalid command arguments. JSON includes schema, server, planned_hour (RFC 3339 UTC), has_failures, next_command, requests and coverage."#)]
pub(crate) struct SyncRatesArgs {
    #[doc = "Override the public Clams rate-server URL. HTTPS, or HTTP to a literal loopback address; no credentials, query or fragment."]
    #[arg(long, value_name = "URL", default_value = clams_rates::CLAMS_RATES_ROOT)]
    pub server: String,
    #[doc = "Comma-separated 3-letter fiat codes other than BTC, for example USD,EUR. Omit to use the setup reporting currency."]
    #[arg(long, value_name = "CODES", value_delimiter = ',')]
    pub fiat: Vec<String>,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams rates get
  clams rates get --fiat EUR --json
  clams rates get --fiat USD --at 2024-01-01 --json

Reads only the local rate cache in an existing book. --fiat defaults to the reporting currency selected by setup and selects a BTC-to-fiat pair; prices are fiat units per BTC. No server is contacted. Use setup to initialize a missing book, and rates sync --fiat CODE to download rates.

--at defaults to the current UTC hour. Explicit values accept RFC 3339 UTC-hour timestamps, YYYY-MM-DD dates (00:00 UTC), or plain decimal Unix seconds on an hour boundary from 2009-01-01 00:00 UTC through 2100-01-01 00:00 UTC. For example, 1704067200 or 2024-01-01 means 2024-01-01 00:00 UTC.

The result is found when a stored rate covers the requested hour, stale when the nearest earlier rate is outside its coverage window, or missing when no rate exists at or before the hour. Later prices are never substituted. Stale results include the earlier price and its age for inspection; accounting reports treat that price as missing.

JSON uses schema clams.rates-get.v1 and includes pair, at (RFC 3339 UTC), status, rate, age_hours, coverage and next_command. A stale or missing lookup names the command that downloads available rates. A rate includes its hour (RFC 3339 UTC), exact decimal price string, source and granularity. Coverage includes archive_through and latest (RFC 3339 UTC or null). Results go to stdout; errors go to stderr.

Exit 0 means the lookup succeeded, including stale or missing results. Exit 1 means invalid input or a root/storage failure. Exit 2 means invalid command arguments."#)]
pub(crate) struct GetRatesArgs {
    #[doc = r" Quote currency; omitted uses the setup reporting currency. Three uppercase letters other than BTC."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = r" RFC 3339 UTC-hour timestamp, YYYY-MM-DD date, or Unix seconds from 2009-01-01 through 2100-01-01; defaults to the current hour."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub at: Option<String>,
}
