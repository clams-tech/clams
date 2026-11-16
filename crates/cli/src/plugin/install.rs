#![doc = "`plugin install`: installs a plugin from a local file, a URL or a registry by name, after you approve the origins it may contact."]

use std::path::{Path, PathBuf};

use clams_engine::plugins::{PluginPackage, PluginSource, PluginStoreError};
use clams_journal::plugin::PluginId;
use serde_json::json;

use super::{access, admit_signer, describe};
use crate::args::plugin::InstallArgs;
use crate::presentation::confirm_removal;
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;
use clams_engine::plugins::{Signer, installed_plugins};

#[doc = "Where `plugin install` reads a plugin from."]
enum Location {
    #[doc = "A component file on this machine."]
    File(PathBuf),
    #[doc = "A component URL, and the plugin id the manifest must name when it came from a registry."]
    Remote(PluginSource, Option<PluginId>),
}

#[doc = "Reads PLUGIN as a URL when it starts with `https://` or `http://`, as a registry name when it is a valid plugin id, and as a file path otherwise."]
fn locate(args: &InstallArgs) -> CliResult<Location> {
    let text = args.plugin.as_str();
    if text.starts_with("https://") || text.starts_with("http://") {
        return Ok(Location::Remote(PluginSource::parse(text)?, None));
    }
    let Ok(plugin) = text.parse::<PluginId>() else {
        return Ok(Location::File(PathBuf::from(text)));
    };
    Ok(Location::Remote(
        PluginSource::in_registry(
            &args
                .registry
                .clone()
                .unwrap_or_else(crate::args::plugin::clams_registry),
            &plugin,
        )?,
        Some(plugin),
    ))
}

#[doc = "Reads or downloads the package and checks that a registry served the plugin it was asked for."]
fn package(args: &InstallArgs, location: Location) -> CliResult<PluginPackage> {
    let (source, expected) = match location {
        Location::File(file) => {
            let manifest = args
                .manifest
                .clone()
                .unwrap_or_else(|| file.with_extension("toml"));
            return Ok(PluginPackage::read(&file, &manifest)?);
        }
        Location::Remote(source, expected) => (source, expected),
    };
    if args.manifest.is_some() {
        return Err(format!(
            "--manifest applies only to a local FILE; {source} is installed with the manifest beside it"
        )
        .into());
    }
    let remote = match (source.latest(), &expected) {
        (Err(PluginStoreError::DownloadStatus { status: 404, .. }), Some(plugin)) => {
            return Err(format!(
                "plugin {plugin} is not in the plugin registry: {source} has no manifest beside it (HTTP 404); check the id, or install the plugin from its publisher's https:// URL or a local file; nothing was installed"
            )
            .into());
        }
        (remote, _) => remote?,
    };
    if let Some(expected) = expected
        && remote.manifest().id() != &expected
    {
        return Err(format!(
            "registry plugin {expected} serves a manifest for plugin {}; nothing was installed",
            remote.manifest().id()
        )
        .into());
    }
    Ok(remote.download()?)
}

pub(super) fn run(args: &InstallArgs, directory: &Path) -> CliResult<Output> {
    let package = package(args, locate(args)?)?;
    let manifest = package.manifest();
    let installed = installed_plugins(directory)?
        .into_iter()
        .find(|installed| installed.manifest().id() == manifest.id());
    admit_signer(
        manifest.id(),
        package.signer(),
        package.source(),
        installed.as_ref(),
    )?;
    let access = access(manifest);
    let subject = format!(
        "plugin {} {} ({})",
        manifest.id(),
        manifest.version(),
        package.signer()
    );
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
    let publisher = match package.signer() {
        Signer::Publisher(key) => Some(key),
        Signer::Unsigned => None,
    };
    let mut value = describe(manifest, package.source(), publisher);
    if let Some(object) = value.as_object_mut() {
        object.insert("schema".to_owned(), json!("clams.plugin-install.v1"));
    }
    record_output(message, status.with(value))
}
