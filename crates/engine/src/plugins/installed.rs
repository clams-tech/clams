#![doc = r" The plugins installed in one directory, and each one loaded at most once per run."]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clams_journal::plugin::PluginId;
use clams_plugin_host::{License, Manifest, Plugin, PluginKind, ReportPlugin};

use super::files::{
    COMPONENT_EXTENSION, PUBLISHER_FILE, SOURCE_FILE, installed_version, plugin_directory,
    read_bounded, read_component, read_manifest, versioned,
};
use super::{PluginSource, PluginStoreError, PublisherKey, required_license};

#[doc = r" Longest stored source URL or publisher key, in bytes."]
const MAX_SOURCE_BYTES: usize = 4096;

#[doc = r" One installed plugin: its manifest, as approved at install, and where it was downloaded from."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledPlugin {
    pub(super) manifest: Manifest,
    pub(super) source: Option<PluginSource>,
    pub(super) publisher: Option<PublisherKey>,
}

impl InstalledPlugin {
    #[doc = r" The installed manifest: id, version and approved origins."]
    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    #[doc = r" The URL the plugin was downloaded from; `None` when it was installed from a local file."]
    #[must_use]
    pub const fn source(&self) -> Option<&PluginSource> {
        self.source.as_ref()
    }

    #[doc = r" The publisher the plugin is pinned to; `None` when it was installed unsigned."]
    #[must_use]
    pub const fn publisher(&self) -> Option<&PublisherKey> {
        self.publisher.as_ref()
    }
}

#[doc = r" Reads the text file `name` in `folder`, trimmed; `None` when there is none."]
fn read_text(folder: &Path, name: &str) -> Result<Option<String>, PluginStoreError> {
    let path = folder.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = read_bounded(&path, MAX_SOURCE_BYTES)?;
    let text = String::from_utf8(bytes)
        .map_err(|source| PluginStoreError::ManifestText { path, source })?;
    Ok(Some(text.trim().to_owned()))
}

#[doc = r" Reads the installed manifest of `plugin`, checked against its path; `None` when not installed."]
pub(super) fn installed(
    directory: &Path,
    plugin: &PluginId,
) -> Result<Option<(Manifest, PathBuf)>, PluginStoreError> {
    let folder = plugin_directory(directory, plugin);
    let Some((version, path)) = installed_version(&folder)? else {
        return Ok(None);
    };
    let manifest = read_manifest(&path)?;
    if manifest.id() != plugin || manifest.version() != version {
        return Err(PluginStoreError::Mismatch { path });
    }
    Ok(Some((
        manifest,
        versioned(&folder, version, COMPONENT_EXTENSION),
    )))
}

#[doc = r" Every plugin installed in `directory`, in id order; none when the directory does not exist."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError`] when the directory or a manifest cannot be read or is invalid."]
pub fn installed_plugins(directory: &Path) -> Result<Vec<InstalledPlugin>, PluginStoreError> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(PluginStoreError::io("list", directory)(error)),
    };
    let mut plugins = Vec::new();
    for entry in entries {
        let name = entry
            .map_err(PluginStoreError::io("list", directory))?
            .file_name();
        let Some(Ok(plugin)) = name.to_str().map(str::parse::<PluginId>) else {
            continue;
        };
        if let Some(installation) = installed_plugin(directory, &plugin)? {
            plugins.push(installation);
        }
    }
    plugins.sort_by(|left, right| left.manifest.id().cmp(right.manifest.id()));
    Ok(plugins)
}

#[doc = "Reads one installed plugin's local manifest and provenance without loading its component. Returns None when the plugin is absent."]
#[doc = "# Errors"]
#[doc = "Returns a storage error when a manifest or provenance file cannot be read or parsed."]
pub fn installed_plugin(
    directory: &Path,
    plugin: &PluginId,
) -> Result<Option<InstalledPlugin>, PluginStoreError> {
    let Some((manifest, _)) = installed(directory, plugin)? else {
        return Ok(None);
    };
    let folder = plugin_directory(directory, plugin);
    let source = read_text(&folder, SOURCE_FILE)?
        .map(|text| PluginSource::parse(&text))
        .transpose()?;
    let publisher = read_text(&folder, PUBLISHER_FILE)?
        .map(|text| PublisherKey::parse(&text))
        .transpose()?;
    Ok(Some(InstalledPlugin {
        manifest,
        source,
        publisher,
    }))
}

#[doc = r" Whether a directory for `plugin` exists under `directory`, even if its manifest is damaged."]
#[must_use]
pub fn plugin_directory_exists(directory: &Path, plugin: &PluginId) -> bool {
    plugin_directory(directory, plugin).is_dir()
}

#[doc = r" Removes every installed version of `plugin` and its stored licenses; returns whether one was"]
#[doc = r" installed."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError::Io`] when the plugin's directory cannot be removed."]
pub fn remove_plugin(directory: &Path, plugin: &PluginId) -> Result<bool, PluginStoreError> {
    let folder = plugin_directory(directory, plugin);
    match fs::remove_dir_all(&folder) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(PluginStoreError::io("remove", &folder)(error)),
    }
}

#[doc = r" The plugins installed in one directory, each compiled the first time a run needs it and"]
#[doc = r" reused for every later sync and re-map of that run."]
pub struct InstalledPlugins {
    directory: PathBuf,
    loaded: BTreeMap<PluginId, Plugin>,
}

impl InstalledPlugins {
    #[doc = r" The plugins installed in `directory`; nothing is read until a plugin is needed."]
    #[must_use]
    pub const fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            loaded: BTreeMap::new(),
        }
    }

    #[doc = r" The installed `plugin`, compiled on first use in this run."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError::NotInstalled`] naming the plugin and how to install it, or the"]
    #[doc = r" error that kept the installed files from loading."]
    pub(crate) fn plugin(&mut self, plugin: &PluginId) -> Result<&mut Plugin, PluginStoreError> {
        load(&self.directory, &mut self.loaded, plugin)
    }

    #[doc = r" The installed `plugin`, compiled on first use in this run, with the license its manifest"]
    #[doc = r" needs: `None` when it declares no `[license]`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors of [`Self::plugin`], and [`PluginStoreError::LicenseRequired`] when the"]
    #[doc = r" manifest declares `[license]` and no license is stored."]
    pub(crate) fn licensed(
        &mut self,
        plugin: &PluginId,
    ) -> Result<(&mut Plugin, Option<License>), PluginStoreError> {
        let loaded = load(&self.directory, &mut self.loaded, plugin)?;
        let license = required_license(&self.directory, loaded.manifest(), None)?;
        Ok((loaded, license))
    }
}

#[doc = r" The connector `plugin` installed in `directory`, compiled into `loaded` on first use."]
fn load<'loaded>(
    directory: &Path,
    loaded: &'loaded mut BTreeMap<PluginId, Plugin>,
    plugin: &PluginId,
) -> Result<&'loaded mut Plugin, PluginStoreError> {
    if !loaded.contains_key(plugin) {
        let (manifest, component) =
            installed(directory, plugin)?.ok_or_else(|| PluginStoreError::NotInstalled {
                plugin: plugin.clone(),
            })?;
        if manifest.kind() != PluginKind::Connector {
            return Err(PluginStoreError::NotConnector {
                plugin: plugin.clone(),
                kind: manifest.kind(),
            });
        }
        let compiled = super::package::load(manifest, &read_component(&component)?)?;
        loaded.insert(plugin.clone(), compiled);
    }
    loaded
        .get_mut(plugin)
        .ok_or_else(|| PluginStoreError::NotInstalled {
            plugin: plugin.clone(),
        })
}

#[doc = r" The installed report plugin `plugin` in `directory`, compiled, with where it came from."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError::NotInstalled`], [`PluginStoreError::NotReport`] for a connector,"]
#[doc = r" or the error that kept the installed files from loading."]
pub fn installed_report(
    directory: &Path,
    plugin: &PluginId,
) -> Result<(InstalledPlugin, ReportPlugin), PluginStoreError> {
    let found =
        installed_plugin(directory, plugin)?.ok_or_else(|| PluginStoreError::NotInstalled {
            plugin: plugin.clone(),
        })?;
    if found.manifest.kind() != PluginKind::Report {
        return Err(PluginStoreError::NotReport {
            plugin: plugin.clone(),
            kind: found.manifest.kind(),
        });
    }
    let component = versioned(
        &plugin_directory(directory, plugin),
        found.manifest.version(),
        COMPONENT_EXTENSION,
    );
    let loaded = super::package::load_report(found.manifest.clone(), &read_component(&component)?)?;
    Ok((found, loaded))
}
