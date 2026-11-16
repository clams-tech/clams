#![doc = "Installs, lists and removes the connector plugins in `$HOME/.clams/plugins`, shared by every book on this machine."]

use std::path::{Path, PathBuf};

use clams_engine::plugins::{
    InstalledPlugin, Manifest, PluginPackage, installed_plugins, remove_plugin,
};
use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_journal::plugin::PluginId;
use serde_json::{Value, json};

use crate::args::plugin::{InstallArgs, PluginCommand, RemoveArgs};
use crate::presentation::confirm_removal;
use crate::storage::{CliResult, Output, output, record_output};
use crate::write_status::WriteStatus;

pub(crate) fn run(command: PluginCommand) -> CliResult<Output> {
    let directory = crate::args::plugins_dir();
    match command {
        PluginCommand::Install(args) => install(&args, &directory),
        PluginCommand::List => list(&directory),
        PluginCommand::Remove(args) => remove(&args, &directory),
    }
}

fn origins(manifest: &Manifest) -> Vec<String> {
    manifest.origins().iter().map(ToString::to_string).collect()
}

fn describe(manifest: &Manifest) -> Value {
    json!({
        "plugin": manifest.id().as_str(),
        "version": manifest.version().to_string(),
        "origins": origins(manifest),
    })
}

fn install(args: &InstallArgs, directory: &Path) -> CliResult<Output> {
    let manifest_path = args
        .manifest
        .clone()
        .unwrap_or_else(|| args.file.with_extension("toml"));
    let package = PluginPackage::read(&args.file, &manifest_path)?;
    let manifest = package.manifest();
    let origins = origins(manifest);
    let access = if origins.is_empty() {
        "which may contact no host".to_owned()
    } else {
        format!("which may contact {}", origins.join(", "))
    };
    let subject = format!("plugin {} {}", manifest.id(), manifest.version());
    confirm_removal(args.confirm, &format!("installing {subject}, {access}"))?;
    let (status, message) = if args.confirm.dry_run {
        (
            WriteStatus::DryRun { would_change: true },
            format!("Would install {subject}, {access}"),
        )
    } else {
        package.install(directory)?;
        (
            WriteStatus::Applied,
            format!("Installed {subject}, {access}"),
        )
    };
    let mut value = describe(manifest);
    if let Some(object) = value.as_object_mut() {
        object.insert("schema".to_owned(), json!("clams.plugin-install.v1"));
    }
    record_output(message, status.with(value))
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
                origins(manifest).join(" "),
            ]
        })
        .collect::<Vec<_>>();
    let message = if rows.is_empty() && !crate::presentation::plain() {
        "No plugins are installed; install one with clams-cli plugin install FILE".to_owned()
    } else {
        crate::table::render(&["PLUGIN", "VERSION", "ORIGINS"], &rows)
    };
    output(
        message,
        json!({
            "schema": "clams.plugin-list.v1",
            "plugins": plugins.iter().map(InstalledPlugin::manifest).map(describe).collect::<Vec<_>>(),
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
