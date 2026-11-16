#![doc = r" A plugin package read from user-chosen files, checked by loading it into the sandbox, and installed."]

use std::fs;
use std::path::Path;

use clams_http::Tls;
use clams_plugin_host::{HostLimits, Manifest, Plugin};

use super::files::{
    COMPONENT_EXTENSION, MANIFEST_EXTENSION, plugin_directory, read_bounded, read_component,
    versioned,
};
use super::{InstalledPlugin, PluginStoreError};

#[doc = r" Compiles and links `wasm` under the production bounds and the bundled public TLS roots."]
pub(super) fn load(manifest: Manifest, wasm: &[u8]) -> Result<Plugin, PluginStoreError> {
    Ok(Plugin::load(
        manifest,
        wasm,
        HostLimits::production()?,
        &Tls::WebPki,
    )?)
}

#[doc = r" A validated plugin component and its manifest, ready to install."]
pub struct PluginPackage {
    manifest: Manifest,
    manifest_text: Vec<u8>,
    component: Vec<u8>,
}

impl PluginPackage {
    #[doc = r" Reads the component at `component` and the manifest at `manifest`, and loads the"]
    #[doc = r" component into the sandbox once to prove it links against the HTTP import alone."]
    #[doc = r" Nothing is installed and the plugin is never called."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError`] for an unreadable or oversized file, an invalid manifest, or a"]
    #[doc = r" component the sandbox refuses."]
    pub fn read(component: &Path, manifest: &Path) -> Result<Self, PluginStoreError> {
        let manifest_text = read_bounded(manifest, clams_plugin_host::MAX_MANIFEST_BYTES)?;
        let parsed = super::files::parse_manifest(manifest, manifest_text.clone())?;
        let component = read_component(component)?;
        load(parsed.clone(), &component)?;
        Ok(Self {
            manifest: parsed,
            manifest_text,
            component,
        })
    }

    #[doc = r" The package's manifest: its id, version and the origins it may contact."]
    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    #[doc = r" Installs the package under `directory` as the plugin's only version: the component, then"]
    #[doc = r" the manifest that completes it, then the removal of every other installed version."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError::Io`] when a file cannot be written or an old one removed."]
    pub fn install(&self, directory: &Path) -> Result<InstalledPlugin, PluginStoreError> {
        let target = plugin_directory(directory, self.manifest.id());
        fs::create_dir_all(&target).map_err(PluginStoreError::io("create", &target))?;
        let version = self.manifest.version();
        let component = versioned(&target, version, COMPONENT_EXTENSION);
        let manifest = versioned(&target, version, MANIFEST_EXTENSION);
        write_replacing(&component, &self.component)?;
        write_replacing(&manifest, &self.manifest_text)?;
        let entries = fs::read_dir(&target).map_err(PluginStoreError::io("list", &target))?;
        for entry in entries {
            let path = entry.map_err(PluginStoreError::io("list", &target))?.path();
            if path != component && path != manifest {
                fs::remove_file(&path).map_err(PluginStoreError::io("remove", &path))?;
            }
        }
        Ok(InstalledPlugin {
            manifest: self.manifest.clone(),
        })
    }
}

#[doc = r" Writes `bytes` beside `path` and renames the file over it, so a reader never sees half a file."]
fn write_replacing(path: &Path, bytes: &[u8]) -> Result<(), PluginStoreError> {
    let partial = path.with_extension("partial");
    fs::write(&partial, bytes).map_err(PluginStoreError::io("write", &partial))?;
    fs::rename(&partial, path).map_err(PluginStoreError::io("install", path))
}
