#![doc = "Arguments of report export, which renders one tax year of realized gains through an installed report plugin."]

use std::path::PathBuf;

use clap::Args;

use crate::args::removal::ConfirmArgs;

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams report export --plugin acme-tax --tax-year 2025 -o reports/2025 --json\n\nJSON schema: clams.report-export.v1. Run with --help for options and licenses.",
    after_long_help = r#"Examples:
  clams report export --plugin acme-tax --tax-year 2025 --output reports/2025
  clams report export --plugin acme-tax --tax-year 2025 --tz +10:00 --method fifo --output reports/2025 --yes --json

Computes realized gains for one tax year (--tax-year 2009..=2099) and passes them to an installed report plugin in an offline sandbox. The plugin's manifest defines tax_year_start, accepted lot_methods, selection_scopes, --option NAME=VALUE flags and any required [license] (fetched via `plugin license fetch`).

Writes returned files and optional PLUGIN-YEAR.pdf (A4 or --paper letter) atomically into --output DIR. Replacing existing files requires --yes when non-interactive or with --json; --dry-run validates without writing. JSON uses schema clams.report-export.v1."#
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
    #[doc = "Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}
