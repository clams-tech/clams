#![doc = "Installs, updates, lists and removes the connector and report plugins in `$HOME/.clams/plugins`, shared by every book on this machine, and fetches the licenses paid plugins need."]

mod get;
mod install;
mod license;
mod update;

use std::path::Path;

use clams_engine::plugins::{
    InstalledPlugin, Manifest, PluginKind, PluginSource, PublisherKey, Signer, admit,
    installed_plugins, plugin_directory_exists, remove_plugin,
};
use clams_journal::plugin::PluginId;
use serde_json::{Value, json};

use crate::args::plugin::{LicenseCommand, PluginCommand, RemoveArgs};
use crate::presentation::confirm_removal;
use crate::storage::{CliResult, Output, output, record_output};
use crate::write_status::WriteStatus;

pub(crate) fn run(command: PluginCommand) -> CliResult<Output> {
    let directory = crate::args::plugins_dir();
    match command {
        PluginCommand::Install(args) => install::run(&args, &directory),
        PluginCommand::Update(args) => update::run(&args, &directory),
        PluginCommand::List => list(&directory),
        PluginCommand::Get { plugin } => get::run(&directory, &plugin),
        PluginCommand::License(args) => match args.command {
            LicenseCommand::Fetch(fetch) => license::fetch(&fetch, &directory),
            LicenseCommand::Login(login) => license::login(&login, &directory),
            LicenseCommand::Status(status) => license::inspect_status(&status, &directory),
        },
        PluginCommand::Delete(args) => remove(&args, &directory),
    }
}

fn origins(manifest: &Manifest) -> Vec<String> {
    manifest.origins().iter().map(ToString::to_string).collect()
}

#[doc = "The license a plugin needs, as a phrase such as `tax-year licenses from https://account.clams.tech`, or `no license`."]
fn license_text(manifest: &Manifest) -> String {
    manifest.license().map_or_else(
        || "no license".to_owned(),
        |license| format!("{} licenses from {}", license.scope(), license.server()),
    )
}

#[doc = "What a plugin is, may contact and needs, as one clause, such as `a connector plugin for clams:connector@1.0.0, which may contact A, B, needing no license`."]
fn access(manifest: &Manifest) -> String {
    let interface = manifest.interface();
    let license = license_text(manifest);
    match manifest.kind() {
        PluginKind::Connector => format!(
            "a connector plugin for {interface}, which may contact {}, needing {license}",
            origins(manifest).join(", ")
        ),
        PluginKind::CsvTemplate => format!("a data-only CSV template for {interface}"),
        PluginKind::Report => {
            format!("a report plugin for {interface}, which can contact no host, needing {license}")
        }
        _ => format!("a plugin for {interface}, needing {license}"),
    }
}

#[doc = "The `license` JSON of a manifest: `{server, scope}`, or null when the plugin needs none."]
fn license_json(manifest: &Manifest) -> Value {
    manifest.license().map_or(Value::Null, |license| {
        json!({"server": license.server().to_string(), "scope": license.scope().as_str()})
    })
}

fn describe(
    manifest: &Manifest,
    source: Option<&PluginSource>,
    publisher: Option<&PublisherKey>,
) -> Value {
    json!({
        "plugin": manifest.id().as_str(),
        "version": manifest.version().to_string(),
        "kind": manifest.kind().as_str(),
        "interface": manifest.interface(),
        "name": manifest.name(),
        "description": manifest.description(),
        "author": manifest.author(),
        "homepage": manifest.homepage(),
        "credential_help": manifest.credential_help(),
        "component_sha256": manifest.component_sha256(),
        "component_url": manifest.component_url(),
        "origins": origins(manifest),
        "source": source.map(ToString::to_string),
        "publisher": publisher.map(PublisherKey::as_str),
        "license": license_json(manifest),
    })
}

#[doc = "Whether `source` is in the Clams plugin registry."]
pub(crate) fn in_clams_registry(source: Option<&PluginSource>) -> bool {
    let registry = crate::args::plugin::clams_registry();
    source.is_some_and(|source| source.to_string().starts_with(&registry))
}

#[doc = "Admits `signer` for `plugin` from `source`: the Clams plugin registry demands its own key, and"]
#[doc = "a plugin already installed with a publisher accepts only that publisher."]
fn admit_signer(
    plugin: &PluginId,
    signer: &Signer,
    source: Option<&PluginSource>,
    installed: Option<&InstalledPlugin>,
) -> CliResult<()> {
    let required = if in_clams_registry(source) {
        Some(crate::args::plugin::clams_registry_key()?)
    } else {
        None
    };
    admit(
        plugin,
        signer,
        installed.and_then(InstalledPlugin::publisher),
        required.as_ref(),
    )?;
    Ok(())
}

fn list(directory: &Path) -> CliResult<Output> {
    let plugins = installed_plugins(directory)?;
    let rows = plugins
        .iter()
        .map(|plugin| {
            let manifest = plugin.manifest();
            vec![
                manifest.id().to_string(),
                manifest.version().to_string(),
                manifest.kind().to_string(),
                manifest.interface(),
                origins(manifest).join(" "),
                plugin
                    .source()
                    .map_or_else(|| "local file".to_owned(), ToString::to_string),
                plugin
                    .publisher()
                    .map_or_else(|| "unsigned".to_owned(), ToString::to_string),
                manifest.license().map_or_else(
                    || "none".to_owned(),
                    |license| format!("{} ({})", license.server(), license.scope()),
                ),
            ]
        })
        .collect::<Vec<_>>();
    let message = if rows.is_empty() && !crate::presentation::plain() {
        "No plugins are installed; install one with clams plugin install PLUGIN".to_owned()
    } else {
        crate::table::render(
            &[
                "Plugin",
                "Version",
                "Kind",
                "Interface",
                "Origins",
                "Source",
                "Publisher",
                "License",
            ],
            &rows,
        )
    };
    output(
        message,
        json!({
            "schema": "clams.plugin-list.v1",
            "items": plugins.iter().map(|plugin| describe(plugin.manifest(), plugin.source(), plugin.publisher())).collect::<Vec<_>>(),
        }),
    )
}

fn connections_using(plugin: &PluginId) -> CliResult<Vec<String>> {
    if !crate::args::data_root().exists() {
        return Ok(Vec::new());
    }
    let engine = crate::book::open()?;
    let connections = engine.read()?.plugin_connections(plugin)?;
    Ok(connections.iter().map(ToString::to_string).collect())
}

fn remove(args: &RemoveArgs, directory: &Path) -> CliResult<Output> {
    let plugin: PluginId = args.plugin.parse()?;
    if !plugin_directory_exists(directory, &plugin) {
        return Err(format!(
            "plugin {plugin} is not installed; run plugin list to see installed plugins"
        )
        .into());
    }
    let users = connections_using(&plugin)?;
    if !users.is_empty() {
        return Err(format!(
            "plugin {plugin} is used by connection {}; delete those connections first, then remove the plugin",
            users.join(", ")
        )
        .into());
    }
    confirm_removal(args.confirm, &format!("removing plugin {plugin}"))?;
    let (status, message) = if args.confirm.dry_run {
        (
            WriteStatus::DryRun { would_change: true },
            format!("Would remove plugin {plugin}"),
        )
    } else {
        remove_plugin(directory, &plugin)?;
        (WriteStatus::Applied, format!("Removed plugin {plugin}"))
    };
    record_output(
        message,
        status.with(json!({"schema": "clams.plugin-delete.v1", "plugin": plugin.as_str()})),
    )
}
