#![doc = "Installs, updates, lists and removes the connector and report plugins in `$HOME/.clams/plugins`, shared by every book on this machine."]

pub(crate) mod account_key;
mod install;
mod update;

use std::path::{Path, PathBuf};

use clams_engine::plugins::{
    InstalledPlugin, Manifest, PluginKind, PluginSource, PublisherKey, Signer, admit,
    installed_plugins, remove_plugin,
};
use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_journal::plugin::PluginId;
use serde_json::{Value, json};

use crate::args::plugin::{PluginCommand, RemoveArgs};
use crate::presentation::confirm_removal;
use crate::storage::{CliResult, Output, output, record_output};
use crate::write_status::WriteStatus;

pub(crate) fn run(command: PluginCommand) -> CliResult<Output> {
    let directory = crate::args::plugins_dir();
    match command {
        PluginCommand::Install(args) => install::run(&args, &directory),
        PluginCommand::Update(args) => update::run(&args, &directory),
        PluginCommand::List => list(&directory),
        PluginCommand::Remove(args) => remove(&args, &directory),
    }
}

fn origins(manifest: &Manifest) -> Vec<String> {
    manifest.origins().iter().map(ToString::to_string).collect()
}

#[doc = "What a plugin is and may contact, as one clause, such as `a connector plugin for clams:connector@1.0.0, which may contact A, B`."]
fn access(manifest: &Manifest) -> String {
    let interface = manifest.interface();
    match manifest.kind() {
        PluginKind::Connector => format!(
            "a connector plugin for {interface}, which may contact {}",
            origins(manifest).join(", ")
        ),
        PluginKind::Report => {
            format!("a report plugin for {interface}, which can contact no host")
        }
    }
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
        "origins": origins(manifest),
        "source": source.map(ToString::to_string),
        "publisher": publisher.map(PublisherKey::as_str),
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
            ]
        })
        .collect::<Vec<_>>();
    let message = if rows.is_empty() && !crate::presentation::plain() {
        "No plugins are installed; install one with clams-cli plugin install PLUGIN".to_owned()
    } else {
        crate::table::render(
            &[
                "PLUGIN",
                "VERSION",
                "KIND",
                "INTERFACE",
                "ORIGINS",
                "SOURCE",
                "PUBLISHER",
            ],
            &rows,
        )
    };
    output(
        message,
        json!({
            "schema": "clams.plugin-list.v1",
            "plugins": plugins.iter().map(|plugin| describe(plugin.manifest(), plugin.source(), plugin.publisher())).collect::<Vec<_>>(),
        }),
    )
}

fn connections_using(plugin: &PluginId) -> CliResult<Vec<String>> {
    let root: PathBuf = crate::args::data_root();
    if !root.exists() {
        return Ok(Vec::new());
    }
    let engine = LocalEngine::open(&root, &LocalEngineFactory::default())?;
    let connections = engine.read()?.plugin_connections(plugin)?;
    Ok(connections.iter().map(ToString::to_string).collect())
}

fn remove(args: &RemoveArgs, directory: &Path) -> CliResult<Output> {
    let plugin: PluginId = args.plugin.parse()?;
    let installed = installed_plugins(directory)?
        .iter()
        .any(|installed| installed.manifest().id() == &plugin);
    if !installed {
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
        status.with(json!({"schema": "clams.plugin-remove.v1", "plugin": plugin.as_str()})),
    )
}
