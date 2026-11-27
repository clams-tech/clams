#![doc = "Arguments of report export, which renders one tax year of realized gains through an installed report plugin."]

use std::path::PathBuf;

use clap::Args;

use crate::args::removal::ConfirmArgs;

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams report export --plugin acme-tax --tax-year 2025 -o reports/2025\n  clams report export --plugin acme-tax --tax-year 2025 --tz +10:00 -o reports/2025 --yes --json\n\nRuns an installed report plugin on one tax year of realized gains. Run `clams report export --help` for options, licenses and JSON schema.",
    after_long_help = r#"Examples:
  clams report export --plugin acme-tax --tax-year 2025 --output reports/2025
  clams report export --plugin acme-tax --tax-year 2025 --tz +10:00 --method fifo --output reports/2025 --yes --json
  clams report export --plugin acme-tax --tax-year 2025 --output reports/2025 --paper letter
  clams report export --plugin uk-tax --tax-year 2025 --tz Europe/London --option form=sa108 --output reports/2025-26

Computes realized gains for one tax year exactly as report realized-gains does, with the whole supporting history establishing basis, and hands them to an installed report plugin (plugin install installs one; plugin list shows its kind). A report plugin imports nothing, so it cannot read files or contact any host; it runs once in a fresh sandbox under the plugin limits and returns text files and an optional document. The tax year is --tax-year (2009 to 2099), the year it starts in: from the first instant of the start day the plugin's manifest declares (tax_year_start, January 1 unless it declares another) inclusive, to the first instant of that day a year later exclusive, read in the gains policy's time zone: --tz, which accepts UTC, a signed HH:MM fixed offset such as +10:00 or an IANA zone name such as America/New_York, else the saved policy's zone, else UTC. Day boundaries follow the zone's daylight-saving changes. Each row carries the holding-period term the plugin's manifest defines, classified by the local acquisition and disposal dates. Unknown proceeds, basis and gains stay explicit; incomplete reports are still exported, so read each network's status.

--fiat, --method and the gains-policy flags --undesignated, --period, --scope, --match, --loss-deferral, --replacement-held, --holding-period and --tz mean and default exactly as in report realized-gains, including the policy saved by settings set --method. The plugin's manifest lists the cost methods it accepts (lot_methods, by the names report realized-gains --json prints as cost_method); a policy with any other cost method is refused before anything is computed, and so is a policy whose --scope is not among the selection scopes the manifest lists in selection_scopes, when it lists any. --network selects one retained source network; omitted, every network is passed. Each --option NAME=VALUE gives one option the plugin's manifest declares; a string-list value is comma separated, empty for none, and a bool is true or false. Options are checked before anything is computed: an unknown, repeated, missing required or invalid option is refused with a message listing every option the plugin declares with its kind and description. Declared defaults apply to options you omit. A paid plugin, whose manifest declares a [license] table, receives the license plugin license fetch stored for it: the one for --tax-year when it is licensed per tax year, else its period license. Without that license stored the export is refused before anything is computed, naming the fetch command. Clams never verifies the license; the plugin does, offline, since it can contact no host.

Files are written into --output DIR, created when missing: each file the plugin returns under its own name (letters, digits, ., - and _, never a path), plus PLUGIN-YEAR.pdf when it returns a document, which clams renders itself on A4 pages, or US Letter with --paper letter, in embedded Noto Sans fonts supporting Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols, so the PDF holds only text, tables and rules: no scripts, links, forms or attachments. Unsupported characters are refused. Replacing existing files asks you to type yes at an interactive terminal; scripts, input without a terminal and --json require --yes. --dry-run computes, runs the plugin and validates its output but writes nothing. Each file is written by atomic replacement; nothing is written when the plugin fails or its output breaks a rule.

Results go to stdout; prompts and errors go to stderr. JSON uses schema clams.report-export.v1 with plugin, version, interface, tax_year, first_day, last_day, time_zone, fiat, gains_policies (as report realized-gains --json prints them), options: [{name, value}] (every option the plugin received, value a string, list of strings or boolean), license (true when a license was passed), output, files: [{name, media_type, bytes, replaced}], networks: [{network, status, rows}] and status (applied or dry_run, with dry_run and would_change). Exit 0 means exported or validated, including an incomplete report; 1 means a missing book, currency or plugin, a refused cost method or option, a missing license, a plugin failure or invalid output, declined confirmation or a write failure; 2 means invalid arguments."#
)]
pub(crate) struct ExportArgs {
    #[doc = "The id of the installed report plugin."]
    #[arg(long, value_name = "ID")]
    pub plugin: String,
    #[doc = "The year the tax year to export starts in, 2009 to 2099."]
    #[arg(long, value_name = "YEAR")]
    pub tax_year: i32,
    #[doc = r" Select one retained source network; omitted passes every network."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[doc = r" Cost method, overriding the saved gains policy; otherwise the saved policy, saved lot method or FIFO."]
    #[arg(long, value_enum, value_name = "METHOD")]
    pub method: Option<super::GainsMethod>,
    #[command(flatten)]
    pub policy: super::GainsPolicyArgs,
    #[doc = r" A plugin option as NAME=VALUE. Run plugin get ID for names, kinds and defaults. Repeat for each option."]
    #[arg(long = "option", value_name = "NAME=VALUE")]
    pub options: Vec<String>,
    #[doc = "Registered reporting currency for costs and proceeds."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "Directory the plugin's files and the PDF are written into."]
    #[arg(short, long, value_name = "DIR")]
    pub output: PathBuf,
    #[doc = "Page size of the PDF."]
    #[arg(long, value_enum, default_value = "a4", value_name = "SIZE")]
    pub paper: crate::pdf::Paper,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}
