#![doc = "Presents one installed plugin's manifest and its report configuration without loading its component."]

use std::fmt::Write as _;
use std::path::Path;

use clams_engine::plugins::{PluginKind, installed_plugin};
use clams_journal::plugin::PluginId;
use serde_json::{Value, json};

use crate::storage::{CliResult, Output, record_output};

pub(super) fn run(directory: &Path, id: &PluginId) -> CliResult<Output> {
    let installed = installed_plugin(directory, id)?.ok_or_else(|| {
        format!("plugin {id} is not installed; run clams-cli plugin list to see installed plugins")
    })?;
    let manifest = installed.manifest();
    let mut value = super::describe(manifest, installed.source(), installed.publisher());
    let mut message = format!(
        "{id} {} is {}.",
        manifest.version(),
        super::access(manifest)
    );
    if manifest.credential_file() {
        message.push_str("\nAuthorize with a read-only API credential using connection authorize --credential-file FILE.");
    }
    if manifest.csv_mapping().is_some() {
        write!(
            &mut message,
            "\nUse clams-cli connection import custom --template {id} to import a matching CSV."
        )?;
    }
    let settings = if let Some(report) = manifest.report() {
        let methods = report.cost_methods().join(", ");
        let scopes = report
            .selection_scopes()
            .map_or_else(|| "all".to_owned(), |scopes| scopes.join(", "));
        write!(
            &mut message,
            "\nCost methods: {methods}\nSelection scopes: {scopes}\nTax year starts: {}\nAccepts loss deferral: {}",
            report.tax_year_start(),
            report.accepts_loss_deferral()
        )?;
        let mut options = Vec::new();
        message.push_str("\nExport options (pass each with --option NAME=VALUE)");
        for option in report.options() {
            write!(&mut message, "\n  {}", option.summary())?;
            options.push(json!({
                "name": option.name(), "kind": option.kind().as_str(),
                "description": option.description(), "required": option.required(),
                "default": option.default_value(),
            }));
        }
        if options.is_empty() {
            message.push_str("\nThis plugin declares no export options.");
        }
        json!({
            "lot_methods": report.cost_methods(), "selection_scopes": report.selection_scopes(),
            "tax_year_start": report.tax_year_start().to_string(),
            "loss_deferral": report.accepts_loss_deferral(), "options": options,
        })
    } else {
        Value::Null
    };
    if let Some(object) = value.as_object_mut() {
        object.insert("schema".to_owned(), json!("clams.plugin-get.v1"));
        object.insert("report".to_owned(), settings);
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
