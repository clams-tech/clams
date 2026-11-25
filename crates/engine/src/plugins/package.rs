#![doc = r" Validation and installation of WebAssembly plugin and data-only CSV template packages."]

use std::fs;
use std::path::Path;

use clams_http::Tls;
use clams_plugin_host::{HostLimits, Manifest, Plugin, PluginKind, ReportPlugin};

use super::files::{
    COMPONENT_EXTENSION, MANIFEST_EXTENSION, PUBLISHER_FILE, SOURCE_FILE, TEMPLATE_EXTENSION,
    plugin_directory, read_bounded, read_component, versioned, write_replacing,
};
use super::license::LICENSES_DIRECTORY;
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

#[doc = "Validates the component in the sandbox or the template mapping through the Custom importer."]
fn check(manifest: Manifest, wasm: Option<&[u8]>) -> Result<(), PluginStoreError> {
    match (manifest.kind(), wasm, manifest.csv_mapping()) {
        (PluginKind::Connector, Some(wasm), _) => load(manifest, wasm).map(drop),
        (PluginKind::Report, Some(wasm), _) => load_report(manifest, wasm).map(drop),
        (PluginKind::CsvTemplate, None, Some(mapping)) => {
            clams_source::csv_mapping::decode_statement_mapping(mapping.as_bytes())
                .map(drop)
                .map_err(|source| PluginStoreError::CsvMapping {
                    plugin: manifest.id().clone(),
                    source,
                })
        }
        (PluginKind::Connector | PluginKind::Report | PluginKind::CsvTemplate, _, _) => {
            Err(PluginStoreError::PayloadMismatch {
                plugin: manifest.id().clone(),
                kind: manifest.kind(),
            })
        }
    }
}

#[doc = r" A validated plugin manifest and its component when executable, ready to install."]
pub struct PluginPackage {
    manifest: Manifest,
    manifest_text: Vec<u8>,
    component: Option<Vec<u8>>,
    source: Option<PluginSource>,
    signer: Signer,
}

impl PluginPackage {
    #[doc = "Reads and validates only the manifest at `manifest` without touching or compiling a component."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`PluginStoreError`] when the manifest cannot be read, is too large, is not UTF-8 or is invalid."]
    pub fn read_manifest(manifest: &Path) -> Result<Manifest, PluginStoreError> {
        super::files::read_manifest(manifest)
    }

    #[doc = "Reads a package manifest and its component for executable plugins."]
    #[doc = "Verifies detached signatures when the manifest names a publisher, then checks the sandbox"]
    #[doc = "linkage of a component or the mapping of a CSV template. Nothing is installed or run."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError`] for an unreadable or oversized file, an invalid manifest, a"]
    #[doc = r" missing or invalid signature, or a component the sandbox refuses."]
    pub fn read(component: &Path, manifest: &Path) -> Result<Self, PluginStoreError> {
        let manifest_text = read_bounded(manifest, clams_plugin_host::MAX_MANIFEST_BYTES)?;
        let parsed = super::files::parse_manifest(manifest, manifest_text.clone())?;
        let has_component = parsed.kind() != PluginKind::CsvTemplate;
        let need_component_sig = has_component && parsed.component_sha256().is_none();
        let signatures = if parsed.publisher().is_some() {
            let read = |path: &Path| read_bounded(&signature_path(path), MAX_SIGNATURE_BYTES);
            Some(Signatures {
                component: need_component_sig.then(|| read(component)).transpose()?,
                manifest: read(manifest)?,
            })
        } else {
            None
        };
        Self::new(
            parsed,
            manifest_text,
            has_component
                .then(|| read_component(component))
                .transpose()?,
            None,
            signatures.as_ref(),
        )
    }

    #[doc = "Verifies the release signatures and validates the package payload."]
    pub(super) fn new(
        manifest: Manifest,
        manifest_text: Vec<u8>,
        component: Option<Vec<u8>>,
        source: Option<PluginSource>,
        signatures: Option<&Signatures>,
    ) -> Result<Self, PluginStoreError> {
        let signer = verify(&manifest, &manifest_text, component.as_deref(), signatures)?;
        check(manifest.clone(), component.as_deref())?;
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
    #[doc = r" file), then the removal of every other installed version. Fetched licenses are kept."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError::Io`] when a file cannot be written or an old one removed."]
    pub fn install(&self, directory: &Path) -> Result<InstalledPlugin, PluginStoreError> {
        let target = plugin_directory(directory, self.manifest.id());
        fs::create_dir_all(&target).map_err(PluginStoreError::io("create", &target))?;
        let version = self.manifest.version();
        let component = versioned(&target, version, COMPONENT_EXTENSION);
        let extension = if let Some(wasm) = self.component.as_deref() {
            write_replacing(&component, wasm)?;
            MANIFEST_EXTENSION
        } else {
            TEMPLATE_EXTENSION
        };
        let manifest = versioned(&target, version, extension);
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
        let licenses = target.join(LICENSES_DIRECTORY);
        let entries = fs::read_dir(&target).map_err(PluginStoreError::io("list", &target))?;
        for entry in entries {
            let path = entry.map_err(PluginStoreError::io("list", &target))?.path();
            let kept = (path == component && self.component.is_some())
                || path == manifest
                || path == licenses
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
