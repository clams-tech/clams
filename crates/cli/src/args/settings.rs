#![doc = "Commands for per-book reporting defaults and the saved Tor proxy."]

use super::removal;
use clap::{Args, Subcommand};

#[doc = "Inspect or edit saved choices without contacting providers."]
#[derive(Args)]
#[command(
    after_help = "Run clams settings get to see the effective cost method and whether it was saved. Use settings set --method to save a cost method or realized-gains policy. To try a policy once, pass --method to report realized-gains."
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
    Clear(SettingsClearArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams settings get\n  clams settings get --json\n\nReads an existing book offline. Fiat and basis use the selected reporting currency; BTC uses its registered native identity. An unset cost method uses FIFO. An unset proxy leaves supported onion targets unavailable; clearnet hosts connect directly. JSON uses schema clams.settings-get.v1 with fiat, basis_asset, asset, method, saved_method, gains_policies and tor_proxy; unavailable selections are null. saved_method is null when the effective method comes from the FIFO default. gains_policies lists the saved realized-gains policies in time order, each with effective_from (null for the first, which applies from the beginning; otherwise the RFC 3339 instant it takes effect) and its building blocks. --plain prints the JSON fields as key/value tab-separated lines. Results go to stdout; errors go to stderr. Exit 0 means shown, 1 means an unavailable book or stored settings, and 2 means invalid arguments."
)]
pub(crate) struct SettingsGetArgs {}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("settings_value").required(true).multiple(true).args(["fiat", "method", "tor_proxy", "tz"])))]
#[command(
    after_help = "Examples:\n  clams settings set --fiat USD --method lifo\n  clams settings set --tz Australia/Sydney\n  clams settings set --tor-proxy 127.0.0.1:9050\n  clams settings set --method fifo --scope custody --effective-from 2025-01-01\n\nRun `clams settings set --help` for full rules and JSON schema.",
    after_long_help = "Examples:\n  clams settings set --fiat USD --method lifo\n  clams settings set --tor-proxy 127.0.0.1:9050\n  clams settings set --method average-cost --match same-day --match days-after:30\n  clams settings set --method fifo --scope custody --effective-from 2025-01-01\n\nRequires an existing book and at least one choice. --fiat accepts a fiat currency code (creating the standard native-fiat asset when needed) or a registered native-fiat asset UUID. Reporting currency and preferences commit together; rejected input changes nothing. Omitted choices are retained and an exact repeat writes nothing. Explicit report --fiat and --method flags override saved defaults for that invocation.\n\n--method accepts every lot and realized-gains cost method plus the building-block flags below. With --effective-from TIMESTAMP, it adds that policy from that instant after the saved ones (replacing one saved for the same instant) and requires an existing saved method. Without --effective-from, overwriting an existing multi-entry dated schedule asks for confirmation (use --yes in scripts or with --json). --dry-run validates and previews proposed settings without writing.\n\nProxy addresses use HOST:PORT or socks5h://HOST:PORT, without credentials, paths or queries. settings clear --tor-proxy clears the choice. JSON uses schema clams.settings-set.v1 with the saved fields of settings get and status: applied, unchanged, or dry_run."
)]
pub(crate) struct SettingsSetArgs {
    #[doc = "Reporting currency code or registered native-fiat asset UUID."]
    #[arg(long, value_name = "CODE_OR_UUID")]
    pub fiat: Option<String>,
    #[doc = "Default cost method (and realized-gains policy when combined with building-block flags or --effective-from)."]
    #[arg(long, value_enum, value_name = "METHOD")]
    pub method: Option<crate::args::report::GainsMethod>,
    #[command(flatten)]
    pub gains: crate::args::report::GainsPolicyArgs,
    #[doc = "Save the --method policy from this RFC 3339 or YYYY-MM-DD instant instead of replacing saved policies."]
    #[arg(long, value_name = "TIMESTAMP", requires = "method")]
    pub effective_from: Option<String>,
    #[doc = "How pre-cutover lots transition at --effective-from [default: carry-over]."]
    #[arg(long, value_enum, value_name = "MODE", requires = "effective_from")]
    pub cutover_mode: Option<crate::args::report::CutoverModeArg>,
    #[doc = "SOCKS5 proxy for onion targets, whose names are resolved remotely."]
    #[arg(long, value_name = "HOST:PORT")]
    pub tor_proxy: Option<String>,
    #[command(flatten)]
    pub confirm: removal::ConfirmArgs,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("settings_clear").required(true).multiple(true).args(["method", "tor_proxy", "tz"])))]
#[command(after_help = removal::help(
    "Examples:\n  clams settings clear --method --dry-run --json\n  clams settings clear --tz --yes\n  clams settings clear --tor-proxy --yes\n\nRequires an existing book and at least one setting. --method returns both the lot method and any saved realized-gains policy schedule to the FIFO default; --tz returns the default reporting timezone to UTC; --tor-proxy removes the saved Tor proxy so supported onion targets become unavailable and clearnet hosts connect directly. The reporting currency has no default; change it with settings set --fiat CODE. Clearing a setting that is not saved writes nothing. JSON uses schema clams.settings-clear.v1 with the fields of settings get and status: applied, unchanged, or dry_run with dry_run=true and would_change. Results go to stdout; prompts and errors go to stderr. Exits: 0 cleared, unchanged or previewed; 1 declined confirmation or storage failure; 2 invalid arguments."
))]
pub(crate) struct SettingsClearArgs {
    #[doc = "Return the cost method and any saved realized-gains policy schedule to the FIFO default."]
    #[arg(long)]
    pub method: bool,
    #[doc = "Remove the saved Tor proxy."]
    #[arg(long)]
    pub tor_proxy: bool,
    #[doc = "Return the default reporting timezone to UTC."]
    #[arg(long)]
    pub tz: bool,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
