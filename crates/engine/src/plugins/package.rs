#![doc = r" A plugin package read from user-chosen files, checked by loading it into the sandbox, and installed."]

use std::fs;
use std::path::Path;

use clams_http::Tls;
use clams_plugin_host::{HostLimits, Manifest, Plugin, PluginKind, ReportPlugin};

use super::files::{
    COMPONENT_EXTENSION, MANIFEST_EXTENSION, PUBLISHER_FILE, SOURCE_FILE, plugin_directory,
    read_bounded, read_component, versioned,
};
use super::signature::{MAX_SIGNATURE_BYTES, SIGNATURE_EXTENSION, Signatures, verify};
use super::{InstalledPlugin, PluginSource, PluginStoreError, Signer};

#[doc = r" The detached signature beside `path`: `<path>.minisig`."]
fn signature_path(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(SIGNATURE_EXTENSION);
    std::path::PathBuf::from(name)
}

#[doc = r" Compiles and links a connector's `wasm` under the production bounds and the bundled public"]
#[doc = r" TLS roots."]
pub(super) fn load(manifest: Manifest, wasm: &[u8]) -> Result<Plugin, PluginStoreError> {
    Ok(Plugin::load(
        manifest,
        wasm,
        HostLimits::production()?,
        &Tls::WebPki,
    )?)
}

#[doc = r" Compiles a report plugin's `wasm` under the production bounds."]
pub(super) fn load_report(
    manifest: Manifest,
    wasm: &[u8],
) -> Result<ReportPlugin, PluginStoreError> {
    Ok(ReportPlugin::load(
        manifest,
        wasm,
        HostLimits::production()?,
    )?)
}

#[doc = r" Loads `wasm` once as the kind its manifest names, proving it links under that world's rules."]
fn check(manifest: Manifest, wasm: &[u8]) -> Result<(), PluginStoreError> {
    match manifest.kind() {
        PluginKind::Connector => load(manifest, wasm).map(drop),
        PluginKind::Report => load_report(manifest, wasm).map(drop),
    }
}

#[doc = r" A validated plugin component and its manifest, ready to install."]
pub struct PluginPackage {
    manifest: Manifest,
    manifest_text: Vec<u8>,
    component: Vec<u8>,
    source: Option<PluginSource>,
    signer: Signer,
}

impl PluginPackage {
    #[doc = r" Reads the component at `component` and the manifest at `manifest`, verifies the"]
    #[doc = r" `.minisig` signatures beside them when the manifest names a publisher, and loads the"]
    #[doc = r" component into the sandbox once to prove it links under its world's import rule: the HTTP"]
    #[doc = r" import alone for a connector, nothing for a report plugin."]
    #[doc = r" Nothing is installed and the plugin is never called."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError`] for an unreadable or oversized file, an invalid manifest, a"]
    #[doc = r" missing or invalid signature, or a component the sandbox refuses."]
    pub fn read(component: &Path, manifest: &Path) -> Result<Self, PluginStoreError> {
        let manifest_text = read_bounded(manifest, clams_plugin_host::MAX_MANIFEST_BYTES)?;
        let parsed = super::files::parse_manifest(manifest, manifest_text.clone())?;
        let signatures = if parsed.publisher().is_some() {
            let read = |path: &Path| read_bounded(&signature_path(path), MAX_SIGNATURE_BYTES);
            Some(Signatures {
                component: read(component)?,
                manifest: read(manifest)?,
            })
        } else {
            None
        };
        Self::new(
            parsed,
            manifest_text,
            read_component(component)?,
            None,
            signatures.as_ref(),
        )
    }

    #[doc = r" Verifies `signatures` for `manifest`, which `manifest_text` holds, and loads `component`"]
    #[doc = r" into the sandbox once."]
    pub(super) fn new(
        manifest: Manifest,
        manifest_text: Vec<u8>,
        component: Vec<u8>,
        source: Option<PluginSource>,
        signatures: Option<&Signatures>,
    ) -> Result<Self, PluginStoreError> {
        let signer = verify(&manifest, &manifest_text, &component, signatures)?;
        check(manifest.clone(), &component)?;
        Ok(Self {
            manifest,
            manifest_text,
            component,
            source,
            signer,
        })
    }

    #[doc = r" The package's manifest: its id, version, kind and what it may do."]
    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    #[doc = r" Who signed the package, verified."]
    #[must_use]
    pub const fn signer(&self) -> &Signer {
        &self.signer
    }

    #[doc = r" The URL the package was downloaded from; `None` for a local file."]
    #[must_use]
    pub const fn source(&self) -> Option<&PluginSource> {
        self.source.as_ref()
    }

    #[doc = r" Installs the package under `directory` as the plugin's only version: the component, then"]
    #[doc = r" the manifest that completes it, then the URL it was downloaded from (none for a local"]
    #[doc = r" file), then the removal of every other installed version."]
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
        let source = target.join(SOURCE_FILE);
        if let Some(url) = &self.source {
            write_replacing(&source, url.to_string().as_bytes())?;
        }
        let publisher = target.join(PUBLISHER_FILE);
        let pinned = match &self.signer {
            Signer::Publisher(key) => {
                write_replacing(&publisher, key.as_str().as_bytes())?;
                Some(key.clone())
            }
            Signer::Unsigned => None,
        };
        let entries = fs::read_dir(&target).map_err(PluginStoreError::io("list", &target))?;
        for entry in entries {
            let path = entry.map_err(PluginStoreError::io("list", &target))?.path();
            let kept = path == component
                || path == manifest
                || (path == source && self.source.is_some())
                || (path == publisher && pinned.is_some());
            if !kept {
                fs::remove_file(&path).map_err(PluginStoreError::io("remove", &path))?;
            }
        }
        Ok(InstalledPlugin {
            manifest: self.manifest.clone(),
            source: self.source.clone(),
            publisher: pinned,
        })
    }
}

#[doc = r" Writes `bytes` beside `path` and renames the file over it, so a reader never sees half a file."]
fn write_replacing(path: &Path, bytes: &[u8]) -> Result<(), PluginStoreError> {
    let partial = path.with_extension("partial");
    fs::write(&partial, bytes).map_err(PluginStoreError::io("write", &partial))?;
    fs::rename(&partial, path).map_err(PluginStoreError::io("install", path))
}
