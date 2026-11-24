#![doc = "Commands for per-book reporting defaults and the saved Tor proxy."]

use super::{removal, report::LotMethod};
use clams_ledger::AssetId;
use clap::{Args, Subcommand};

#[doc = "Inspect or edit saved choices without contacting providers."]
#[derive(Args)]
#[command(
    after_help = "Run clams-cli settings get to see the effective lot method and whether it was saved. Use settings set --method for a book-wide lot order, or --gains-method for the realized-gains policy. To try a policy once, pass --method to report realized-gains."
)]
pub(crate) struct SettingsArgs {
    #[command(subcommand)]
    pub command: SettingsCommand,
}

#[doc = "Saved settings operations."]
#[derive(Subcommand)]
pub(crate) enum SettingsCommand {
    #[doc = "Get the effective reporting defaults and saved proxy."]
    Get(SettingsGetArgs),
    #[doc = "Save supplied choices, preserving omitted settings."]
    Set(SettingsSetArgs),
    #[doc = "Return named settings to their defaults: FIFO for the method and no Tor proxy."]
    Unset(SettingsUnsetArgs),
}

#[derive(Args)]
#[command(
    after_help = "Reads an existing book offline. Fiat and basis use the selected reporting currency; BTC uses its registered native identity. An unset lot method uses FIFO. An unset proxy leaves supported onion targets unavailable; clearnet hosts connect directly. JSON uses schema clams.settings-get.v1 with fiat, basis_asset, asset, method, gains_policies and tor_proxy; unavailable selections are null. saved_method is null when the effective method comes from the FIFO default. gains_policies lists the saved realized-gains policies in time order, each with effective_from (null for the first, which applies from the beginning; otherwise the RFC 3339 instant it takes effect) and its building blocks; the human Gains method line names each cost method and when it starts. --plain prints the JSON fields as key/value tab-separated lines. Results go to stdout; errors go to stderr. Exit 0 means shown, 1 means an unavailable book or stored settings, and 2 means invalid arguments."
)]
pub(crate) struct SettingsGetArgs {}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("settings_value").required(true).multiple(true).args(["fiat", "basis_asset", "method", "gains_method", "tor_proxy"])))]
#[command(
    after_help = "Examples:\n  clams-cli settings set --fiat USD --method lifo\n  clams-cli settings set --tor-proxy 127.0.0.1:9050\n  clams-cli settings set --gains-method average-cost --match same-day --match days-after:30\n  clams-cli settings set --gains-method fifo --scope custody --effective-from 2025-01-01T00:00:00Z\n\nRequires an existing book and at least one choice. --fiat creates the standard native-fiat asset when needed; --basis-asset selects an existing fiat instead. Reporting currency and preferences commit together; rejected input changes nothing. Omitted choices are retained and an exact repeat writes nothing. Explicit report --fiat and --method flags override saved defaults for that invocation. --gains-method saves a whole realized-gains policy from it and the building-block flags, which mean what they mean for report realized-gains; it replaces every saved policy, and building-block flags without --gains-method are rejected. With --effective-from RFC3339 it instead adds that policy from that instant after the saved ones, replacing one saved for the same instant; it needs a saved policy from the beginning. A report applies to each event the policy in force at it. At each change every matching, deferral and averaging window closes: earlier disposals settle with only earlier events, and a later disposal matches only later events. Lots carry over: between lot methods unchanged; into average-cost, periodic-average or portfolio-proportional they merge into the pooled position; out of those, each location's pooled position becomes one lot at its average cost, held since its earliest acquisition. From --scope pool to --scope custody the open lots, walked in the new method's order, fill each custody up to its balance at that instant, the custody holding the oldest units first, after the lots saved for it with designation cutover set; from custody to pool they merge.\n\nProxy addresses use HOST:PORT or socks5h://HOST:PORT, without credentials, paths or queries. settings unset --tor-proxy clears the choice. For onion hosts, sync uses the proxy for Bitcoin and Liquid onchain sources (Electrum, Esplora, Bitcoin Core RPC), phoenixd and NWC relays. Commando uses it for onion peers. Clearnet hosts connect directly. LND, CLN REST and rates use direct connections. Supported onion targets require a proxy. Saving a choice contacts no provider. JSON uses schema clams.settings-set.v1 with the saved fields of settings get, including gains_policies, and status: applied when anything was written, unchanged for an exact repeat. --plain prints the same fields as key/value tab-separated lines. Results go to stdout, errors to stderr, and no prompt is used. Exits: 0 saved or unchanged; 1 invalid choices or storage failure; 2 invalid arguments."
)]
pub(crate) struct SettingsSetArgs {
    #[doc = "Reporting currency code; alternative to --basis-asset."]
    #[arg(long, conflicts_with = "basis_asset", value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "Registered native-fiat asset UUID; alternative to --fiat."]
    #[arg(long, value_name = "UUID")]
    pub basis_asset: Option<AssetId>,
    #[doc = "Default selection method for lot reports."]
    #[arg(long, value_enum)]
    pub method: Option<LotMethod>,
    #[doc = "Save a realized-gains policy with this cost method and the building-block flags below."]
    #[arg(long, value_enum, value_name = "METHOD")]
    pub gains_method: Option<crate::args::report::GainsMethod>,
    #[command(flatten)]
    pub gains: crate::args::report::GainsPolicyArgs,
    #[doc = "Save the --gains-method policy from this RFC 3339 instant, after the saved policies, instead of replacing them."]
    #[arg(long, value_name = "RFC3339", requires = "gains_method")]
    pub effective_from: Option<String>,
    #[doc = "How pre-cutover lots transition at --effective-from [default: carry-over]."]
    #[arg(long, value_enum, value_name = "MODE", requires = "effective_from")]
    pub cutover_mode: Option<crate::args::report::CutoverModeArg>,
    #[doc = "SOCKS5 proxy for onion targets, whose names are resolved remotely."]
    #[arg(long, value_name = "HOST:PORT")]
    pub tor_proxy: Option<String>,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("settings_unset").required(true).multiple(true).args(["fiat", "basis_asset", "method", "gains", "tor_proxy"])))]
#[command(after_help = removal::help(
    "Examples:\n  clams-cli settings unset --method --dry-run --json\n  clams-cli settings unset --tor-proxy --yes\n\nRequires an existing book and at least one setting. Each flag returns its saved choice to the value settings get reports when nothing is saved: --method to FIFO, --gains to no saved realized-gains policy and --tor-proxy to no proxy, so supported onion targets become unavailable and clearnet hosts connect directly. --fiat and --basis-asset are rejected: the reporting currency has no default, so choose another with settings set --fiat CODE or --basis-asset UUID instead. Unsetting a setting that is not saved writes nothing. JSON uses schema clams.settings-unset.v1 with the fields of settings get and status: applied, unchanged, or dry_run with dry_run=true and would_change. Results go to stdout; prompts and errors go to stderr. Exits: 0 unset, unchanged or previewed; 1 a rejected setting, declined confirmation or storage failure; 2 invalid arguments."
))]
pub(crate) struct SettingsUnsetArgs {
    #[command(flatten)]
    pub currency: UnsetCurrencyArgs,
    #[command(flatten)]
    pub preferences: UnsetPreferenceArgs,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[doc = "Reporting-currency flags, which unset rejects because the currency has no default."]
#[derive(Args)]
pub(crate) struct UnsetCurrencyArgs {
    #[doc = "Reporting currency code; rejected because the reporting currency has no default."]
    #[arg(long)]
    pub fiat: bool,
    #[doc = "Reporting currency asset; rejected because the reporting currency has no default."]
    #[arg(long)]
    pub basis_asset: bool,
}

#[doc = "Preferences that unset returns to their defaults."]
#[derive(Args)]
pub(crate) struct UnsetPreferenceArgs {
    #[doc = "Return the lot method to its FIFO default."]
    #[arg(long)]
    pub method: bool,
    #[doc = "Remove the saved realized-gains policy, so realized gains use the lot method."]
    #[arg(long)]
    pub gains: bool,
    #[doc = "Remove the saved Tor proxy."]
    #[arg(long)]
    pub tor_proxy: bool,
}
