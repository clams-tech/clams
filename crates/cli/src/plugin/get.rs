#![doc = "Presents one installed plugin's manifest and its report configuration without loading its component."]

use std::fmt::Write as _;
use std::path::Path;

use clams_engine::plugins::{
    Manifest, OptionDeclaration, PluginKind, installed_plugin, list_stored_licenses,
};
use clams_journal::plugin::PluginId;
use serde_json::{Value, json};

use super::license::status::{format_license_line, license_entry_json, now_unix_seconds};
use crate::storage::{CliResult, Output, record_output};

fn append_metadata(manifest: &Manifest, message: &mut String) -> CliResult<()> {
    if let Some(name) = manifest.name() {
        write!(message, "\nName: {name}")?;
    }
    if let Some(description) = manifest.description() {
        write!(message, "\nDescription: {description}")?;
    }
    if let Some(author) = manifest.author() {
        write!(message, "\nAuthor: {author}")?;
    }
    if let Some(homepage) = manifest.homepage() {
        write!(message, "\nHomepage: {homepage}")?;
    }
    if manifest.credential_file() {
        message.push_str("\nAuthorize with a read-only API credential using connection authorize --credential-file FILE.");
    }
    if let Some(help) = manifest.credential_help() {
        write!(message, "\nCredential help: {help}")?;
    }
    Ok(())
}

fn render_options(
    heading: &str,
    empty_note: &str,
    declarations: &[OptionDeclaration],
    message: &mut String,
) -> CliResult<Vec<Value>> {
    let mut options = Vec::with_capacity(declarations.len());
    write!(message, "\n{heading}")?;
    for option in declarations {
        write!(message, "\n  {}", option.summary())?;
        let mut item = json!({
            "name": option.name(),
            "kind": option.kind().as_str(),
            "description": option.description(),
            "required": option.required(),
            "default": option.default_value(),
        });
        if !option.choices().is_empty()
            && let Some(object) = item.as_object_mut()
        {
            object.insert("choices".to_owned(), json!(option.choices()));
        }
        options.push(item);
    }
    if options.is_empty() {
        write!(message, "\n{empty_note}")?;
    }
    Ok(options)
}

fn connector_settings(manifest: &Manifest, message: &mut String) -> CliResult<Value> {
    if manifest.user_endpoint() {
        message
            .push_str("\nUser endpoint: required (pass --endpoint URL on connection add plugin)");
    } else {
        message.push_str("\nUser endpoint: none");
    }
    let options = render_options(
        "Connector options (pass each with --option NAME=VALUE)",
        "This connector declares no options.",
        manifest.connector_options(),
        message,
    )?;
    Ok(json!({
        "user_endpoint": manifest.user_endpoint(),
        "options": options,
    }))
}

fn report_settings(
    report: &clams_engine::plugins::ReportRequirements,
    message: &mut String,
) -> CliResult<Value> {
    let inputs: Vec<&'static str> = report
        .inputs()
        .iter()
        .map(|dataset| dataset.as_str())
        .collect();
    let methods = if report.cost_methods().is_empty() {
        "none".to_owned()
    } else {
        report.cost_methods().join(", ")
    };
    let scopes = report
        .selection_scopes()
        .map_or_else(|| "all".to_owned(), |scopes| scopes.join(", "));
    let currencies = report
        .currencies()
        .map_or_else(|| "any".to_owned(), |codes| codes.join(", "));
    write!(
        message,
        "\nInputs: {}\nCurrencies: {currencies}\nCost methods: {methods}\nSelection scopes: {scopes}\nTax year starts: {}\nAccepts loss deferral: {}",
        inputs.join(", "),
        report.tax_year_start(),
        report.accepts_loss_deferral()
    )?;
    if let Some(zone) = report.default_time_zone() {
        write!(message, "\nDefault time zone: {zone}")?;
    }
    let options = render_options(
        "Export options (pass each with --option NAME=VALUE)",
        "This plugin declares no export options.",
        report.options(),
        message,
    )?;
    Ok(json!({
        "inputs": inputs,
        "currencies": report.currencies(),
        "default_time_zone": report.default_time_zone().map(|zone| zone.to_string()),
        "lot_methods": report.cost_methods(),
        "selection_scopes": report.selection_scopes(),
        "tax_year_start": report.tax_year_start().to_string(),
        "loss_deferral": report.accepts_loss_deferral(),
        "options": options,
    }))
}

pub(super) fn run(directory: &Path, id: &PluginId) -> CliResult<Output> {
    let installed = installed_plugin(directory, id)?.ok_or_else(|| {
        format!("plugin {id} is not installed; run clams plugin list to see installed plugins")
    })?;
    let manifest = installed.manifest();
    let mut value = super::describe(manifest, installed.source(), installed.publisher());
    let mut message = format!(
        "{id} {} is {}.",
        manifest.version(),
        super::access(manifest)
    );
    append_metadata(manifest, &mut message)?;
    if manifest.csv_mapping().is_some() {
        write!(
            &mut message,
            "\nUse clams connection add custom --label LABEL --template {id} to import matching CSVs."
        )?;
    }
    let connector = if manifest.kind() == PluginKind::Connector {
        connector_settings(manifest, &mut message)?
    } else {
        Value::Null
    };
    let settings = match manifest.report() {
        Some(report) => report_settings(report, &mut message)?,
        None => Value::Null,
    };
    let stored_licenses = if manifest.license().is_some() {
        let licenses = list_stored_licenses(directory, id, now_unix_seconds())?;
        if licenses.is_empty() {
            message.push_str("\nStored licenses: none");
        } else {
            message.push_str("\nStored licenses:");
            for info in &licenses {
                write!(&mut message, "\n  {}", format_license_line(info))?;
            }
        }
        Some(licenses.iter().map(license_entry_json).collect::<Vec<_>>())
    } else {
        None
    };
    if let Some(object) = value.as_object_mut() {
        object.insert("schema".to_owned(), json!("clams.plugin-get.v1"));
        object.insert("connector".to_owned(), connector);
        object.insert("report".to_owned(), settings);
        if let Some(licenses) = stored_licenses {
            object.insert("stored_licenses".to_owned(), json!(licenses));
        }
        let authorization =
            (manifest.kind() == PluginKind::Connector).then_some(if manifest.credential_file() {
                "credential_file"
            } else {
                "browser"
            });
        object.insert("authorization".to_owned(), json!(authorization));
    }
    record_output(message, value)
}
