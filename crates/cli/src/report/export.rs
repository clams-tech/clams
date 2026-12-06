#![doc = "Runs report export: one tax year of realized gains rendered by an installed report plugin, its files and PDF written into a directory."]

mod files;

use std::path::Path;

use clams_engine::plugins::{
    ExportedReport, PluginOption, ReportExportRequest, check_currency, check_options, check_policy,
    installed_report, plugin_tax_year, required_license,
};
use clams_journal::plugin::PluginId;
use clams_lots::PolicySchedule;
use clams_reports::realized_gains::GainsLimits;
use clams_reports::tax_year::TaxYear;
use serde_json::{Value, json};

use crate::args::report::ExportArgs;
use crate::storage::CliResult;
use crate::write_status::WriteStatus;
use files::{Planned, Written};

const MAX_ROWS_PER_DISPOSAL: usize = 100_000;
const MAX_COVERAGE_ISSUES: usize = 10_000;
const MAX_DISPOSALS: u64 = 1_000_000;
const MAX_TOTAL_ROWS: u64 = 4_000_000;

#[doc = r" What was exported, for presentation."]
struct Summary<'summary> {
    plugin: &'summary PluginId,
    version: String,
    interface: String,
    tax_year: TaxYear,
    fiat: String,
    policy: PolicySchedule,
    options: Vec<PluginOption>,
    license: bool,
    output: &'summary Path,
}

fn planned(
    output: clams_engine::plugins::ReportOutput,
    args: &ExportArgs,
    plugin: &PluginId,
) -> CliResult<Vec<Planned>> {
    let mut planned: Vec<Planned> = output
        .files
        .into_iter()
        .map(|file| Planned {
            name: file.name().to_owned(),
            media_type: file.media_type(),
            bytes: file.into_bytes(),
        })
        .collect();
    if let Some(document) = &output.document {
        planned.push(Planned {
            name: format!("{plugin}-{}.pdf", args.tax_year),
            media_type: "application/pdf",
            bytes: crate::pdf::render(document, args.paper).map_err(crate::failure::context(
                "the plugin's document cannot be drawn as a PDF; ask the plugin's author to spell it otherwise",
            ))?,
        });
    }
    Ok(planned)
}

pub(super) fn run(
    args: &ExportArgs,
    json_output: bool,
    cancellation: &clams_engine::CancellationToken,
) -> CliResult<String> {
    let plugin_id: PluginId = args.plugin.parse()?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let directory = read.report_output_directory(&args.output)?;
    let plugins = crate::args::plugins_dir();
    let (_, plugin) = match installed_report(&plugins, &plugin_id) {
        Ok(loaded) => loaded,
        Err(error @ clams_engine::plugins::PluginStoreError::NotInstalled { .. }) => {
            return Err(crate::failure::context(format!(
                "report plugin `{plugin_id}` is not installed; install it with `clams plugin install {plugin_id}` (from https://account.clams.tech/v1/plugins/, a plugin URL, or a local file) or run `clams plugin list` to inspect installed plugins"
            ))(error));
        }
        Err(error) => return Err(error.into()),
    };
    let license = required_license(&plugins, plugin.manifest(), Some(args.tax_year))?;
    let settings = read.settings()?;
    let mut policy = super::gains_policy::effective(&settings, args.method, &args.policy)?;
    if args.policy.tz.is_none()
        && settings.gains.is_none()
        && let Some(default_zone) = plugin.requirements().default_time_zone()
    {
        let first = policy.first();
        let updated = clams_lots::GainsPolicy::try_new(
            first.method(),
            first.scope(),
            first.matching().to_vec(),
            first.deferral(),
            default_zone,
        )?
        .with_fee_policy(first.fee_policy())?;
        policy = updated.into();
    }
    let tax_year = plugin_tax_year(&plugin, args.tax_year, &policy)?;
    check_policy(&plugin, &policy, &tax_year)?;
    let options = check_options(&plugin, &args.options)?;
    let fiat = crate::setup::reporting_fiat(&read, args.fiat.as_deref())?;
    check_currency(&plugin, &fiat)?;
    let summary = Summary {
        plugin: &plugin_id,
        version: plugin.manifest().version().to_string(),
        interface: plugin.manifest().interface(),
        tax_year,
        fiat: fiat.as_str().to_owned(),
        policy: policy.clone(),
        options: options.clone(),
        license: license.is_some(),
        output: &args.output,
    };
    let limits = GainsLimits::try_new(
        MAX_ROWS_PER_DISPOSAL,
        MAX_COVERAGE_ISSUES,
        MAX_DISPOSALS,
        MAX_TOTAL_ROWS,
    )?;
    let request = ReportExportRequest::new(fiat, policy, tax_year, limits)
        .with_network(args.network.clone())
        .with_options(options)
        .with_license(license);
    let ExportedReport {
        output, networks, ..
    } = read.export_report(
        &plugin,
        &request,
        crate::display::now_timestamp(),
        cancellation,
    )?;
    let planned = planned(output, args, &plugin_id)?;
    let (status, written) = files::write(&directory, &planned, args.confirm)?;
    if json_output {
        Ok(crate::presentation::format_json(
            &status.with(json_value(&summary, &networks, &written)),
        )?)
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(
            &status.with(json_value(&summary, &networks, &written)),
        ))
    } else {
        Ok(human(&summary, &networks, &written, status))
    }
}

fn json_value(
    summary: &Summary<'_>,
    networks: &[clams_engine::plugins::ExportedNetwork],
    written: &[Written],
) -> Value {
    json!({
        "schema": "clams.report-export.v1",
        "plugin": summary.plugin.as_str(),
        "version": summary.version,
        "interface": summary.interface,
        "tax_year": summary.tax_year.year(),
        "first_day": summary.tax_year.first_day().to_string(),
        "last_day": summary.tax_year.last_day().to_string(),
        "time_zone": summary.tax_year.zone().to_string(),
        "fiat": summary.fiat,
        "gains_policies": super::gains_policy::schedule_json(&summary.policy),
        "options": summary.options.iter().map(|option| json!({
            "name": option.name,
            "value": option.value,
        })).collect::<Vec<_>>(),
        "license": summary.license,
        "output": summary.output.display().to_string(),
        "files": written.iter().map(|file| json!({
            "name": file.name,
            "media_type": file.media_type,
            "bytes": file.bytes,
            "replaced": file.replaced,
        })).collect::<Vec<_>>(),
        "networks": networks.iter().map(|network| json!({
            "network": network.network,
            "status": network.status.as_str(),
            "rows": network.rows,
        })).collect::<Vec<_>>(),
    })
}

fn human(
    summary: &Summary<'_>,
    networks: &[clams_engine::plugins::ExportedNetwork],
    written: &[Written],
    status: WriteStatus,
) -> String {
    let verb = match status {
        WriteStatus::DryRun { .. } => "Dry run: would write",
        WriteStatus::Applied | WriteStatus::Unchanged => "Wrote",
    };
    let mut lines = vec![format!(
        "{verb} tax year {} ({} to {}, {}) from plugin {} {} with {} in {} to {}:",
        summary.tax_year.year(),
        summary.tax_year.first_day(),
        summary.tax_year.last_day(),
        summary.tax_year.zone(),
        summary.plugin,
        summary.version,
        super::gains_policy::schedule_text(&summary.policy),
        summary.fiat,
        summary.output.display()
    )];
    lines.extend(written.iter().map(|file| {
        let replaced = if file.replaced { ", replaced" } else { "" };
        format!(
            "  {} ({}, {} bytes{replaced})",
            file.name, file.media_type, file.bytes
        )
    }));
    lines.extend(networks.iter().map(|network| {
        format!(
            "Network {}: {}, {} rows",
            network.network,
            network.status.as_str(),
            network.rows
        )
    }));
    if summary.license {
        lines.push("The plugin received its stored license.".to_owned());
    }
    if matches!(status, WriteStatus::DryRun { .. }) {
        lines.push("Nothing was written.".to_owned());
    }
    lines.join("\n")
}
