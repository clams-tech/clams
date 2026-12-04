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
use clams_engine::plugins::{Signer, installed_plugin};

#[doc = "Where `plugin install` reads a plugin from."]
enum Location {
    #[doc = "A component file on this machine."]
    File(PathBuf),
    #[doc = "A component URL, and the plugin id the manifest must name when it came from a registry."]
    Remote(PluginSource, Option<PluginId>),
}

#[doc = "A manifest inspected before downloading or compiling the component."]
enum PendingPackage {
    Local {
        file: PathBuf,
        manifest_path: PathBuf,
        manifest: Box<clams_engine::plugins::Manifest>,
    },
    Remote {
        remote: Box<clams_engine::plugins::RemotePlugin>,
        source: PluginSource,
    },
}

impl PendingPackage {
    fn manifest(&self) -> &clams_engine::plugins::Manifest {
        match self {
            Self::Local { manifest, .. } => manifest,
            Self::Remote { remote, .. } => remote.manifest(),
        }
    }

    const fn source(&self) -> Option<&PluginSource> {
        match self {
            Self::Local { .. } => None,
            Self::Remote { source, .. } => Some(source),
        }
    }

    fn load(self) -> CliResult<PluginPackage> {
        match self {
            Self::Local {
                file,
                manifest_path,
                ..
            } => Ok(PluginPackage::read(&file, &manifest_path)?),
            Self::Remote { remote, .. } => Ok(remote.download()?),
        }
    }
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

#[doc = "Inspects the manifest before downloading or compiling any WebAssembly component."]
fn inspect(args: &InstallArgs, location: Location) -> CliResult<PendingPackage> {
    let (source, expected) = match location {
        Location::File(file) => {
            let manifest_path = args
                .manifest
                .clone()
                .unwrap_or_else(|| file.with_extension("toml"));
            let manifest = Box::new(PluginPackage::read_manifest(&manifest_path)?);
            return Ok(PendingPackage::Local {
                file,
                manifest_path,
                manifest,
            });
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
    Ok(PendingPackage::Remote {
        remote: Box::new(remote),
        source,
    })
}

pub(super) fn run(args: &InstallArgs, directory: &Path) -> CliResult<Output> {
    let pending = inspect(args, locate(args)?)?;
    let claimed = Signer::claimed(pending.manifest())?;
    let installed = installed_plugin(directory, pending.manifest().id())?;
    admit_signer(
        pending.manifest().id(),
        &claimed,
        pending.source(),
        installed.as_ref(),
    )?;
    let access = access(pending.manifest());
    let subject = format!(
        "plugin {} {} ({claimed})",
        pending.manifest().id(),
        pending.manifest().version()
    );
    confirm_removal(
        args.confirm.into(),
        &format!("installing {subject}, {access}"),
    )?;
    let package = pending.load()?;
    admit_signer(
        package.manifest().id(),
        package.signer(),
        package.source(),
        installed.as_ref(),
    )?;
    let manifest = package.manifest();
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
        Signer::Unsigned | _ => None,
    };
    let mut value = describe(manifest, package.source(), publisher);
    if let Some(object) = value.as_object_mut() {
        object.insert("schema".to_owned(), json!("clams.plugin-install.v1"));
    }
    record_output(message, status.with(value))
}
