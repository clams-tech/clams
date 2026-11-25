#![doc = r" Validated plugin URLs and bounded downloads of manifests, components and detached signatures."]

use std::fmt;
use std::time::{Duration, Instant};

use clams_http::{ApiRoot, Ceiling, Cleartext, Fetcher, Limits, Tls};
use clams_journal::plugin::PluginId;
use clams_plugin_host::{MAX_COMPONENT_BYTES, MAX_MANIFEST_BYTES, Manifest, PluginKind};

use super::PluginStoreError;
use super::files::{COMPONENT_EXTENSION, MANIFEST_EXTENSION};
use super::package::PluginPackage;
use super::signature::{MAX_SIGNATURE_BYTES, SIGNATURE_EXTENSION, Signatures};

#[doc = r" Longest one download of a manifest or component may take."]
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

#[doc = r" A validated plugin URL: `https://` (or `http://` to a literal loopback address) with a path"]
#[doc = r" ending in `<name>.wasm` or `<name>.toml`, no query, fragment or user."]
#[derive(Clone)]
pub struct PluginSource {
    directory: ApiRoot,
    stem: String,
    text: String,
}

impl fmt::Debug for PluginSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("PluginSource")
            .field(&self.text)
            .finish()
    }
}

impl PartialEq for PluginSource {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for PluginSource {}

impl fmt::Display for PluginSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}

impl PluginSource {
    #[doc = r" Parses a plugin URL naming its component or manifest."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError::Source`] for anything but an HTTPS or loopback HTTP URL whose"]
    #[doc = r" path ends in a `.wasm` or `.toml` file name, without query, fragment or user."]
    pub fn parse(text: &str) -> Result<Self, PluginStoreError> {
        let rejected = || PluginStoreError::Source {
            url: text.to_owned(),
        };
        let (directory, file) = text.rsplit_once('/').ok_or_else(rejected)?;
        let stem = file
            .rsplit_once('.')
            .filter(|(_, extension)| matches!(*extension, COMPONENT_EXTENSION | MANIFEST_EXTENSION))
            .map(|(stem, _)| stem)
            .filter(|stem| !stem.is_empty() && !stem.contains(['?', '#', '%']))
            .ok_or_else(rejected)?;
        let directory = ApiRoot::parse(&format!("{directory}/"), Cleartext::LiteralLoopback)
            .or(Err(rejected()))?;
        Ok(Self {
            directory,
            stem: stem.to_owned(),
            text: text.to_owned(),
        })
    }

    #[doc = r" The component URL of `plugin` in the registry at `registry`: `<registry>/<plugin>.wasm`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError::Source`] when `registry` is not an HTTPS or loopback HTTP URL"]
    #[doc = r" without query, fragment or user."]
    pub fn in_registry(registry: &str, plugin: &PluginId) -> Result<Self, PluginStoreError> {
        let rejected = || PluginStoreError::Source {
            url: registry.to_owned(),
        };
        let root = ApiRoot::parse(registry, Cleartext::LiteralLoopback).or(Err(rejected()))?;
        let url = root
            .join(&format!("{plugin}.{COMPONENT_EXTENSION}"))
            .or(Err(rejected()))?;
        Self::parse(url.as_str())
    }

    #[doc = r" Downloads and validates the manifest beside the component; the component is not fetched."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError`] when the manifest cannot be downloaded, is not a success"]
    #[doc = r" response, or is invalid."]
    pub fn latest(&self) -> Result<RemotePlugin, PluginStoreError> {
        let limits = Limits::new(
            DOWNLOAD_TIMEOUT,
            MAX_COMPONENT_BYTES,
            Ceiling {
                max_timeout: None,
                max_response_bytes: MAX_COMPONENT_BYTES,
            },
        )
        .map_err(|source| self.download_error(MANIFEST_EXTENSION, source))?;
        let fetcher = Fetcher::new(self.directory.clone(), limits, Tls::WebPki);
        let manifest_text = self.get(&fetcher, MANIFEST_EXTENSION, MAX_MANIFEST_BYTES)?;
        let manifest = super::files::parse_manifest(
            std::path::Path::new(&self.file(MANIFEST_EXTENSION)),
            manifest_text.clone(),
        )?;
        Ok(RemotePlugin {
            source: self.clone(),
            fetcher,
            manifest,
            manifest_text,
        })
    }

    fn file(&self, extension: &str) -> String {
        format!("{}.{extension}", self.stem)
    }

    #[doc = r" The URL of the file beside the component with `extension`."]
    fn url_of(&self, extension: &str) -> String {
        let (directory, _) = self.text.rsplit_once('/').unwrap_or((&self.text, ""));
        format!("{directory}/{}", self.file(extension))
    }

    fn download_error(&self, extension: &str, source: clams_http::Error) -> PluginStoreError {
        PluginStoreError::Download {
            url: self.url_of(extension),
            source,
        }
    }

    fn get(
        &self,
        fetcher: &Fetcher,
        extension: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, PluginStoreError> {
        let url = self.url_of(extension);
        let deadline = fetcher
            .deadline(None::<Instant>)
            .map_err(|source| self.download_error(extension, source))?;
        let reply = fetcher
            .execute_with_limit(deadline, max_bytes, |client| client.get(url.as_str()))
            .map_err(|source| self.download_error(extension, source))?;
        if reply.status != 200 {
            return Err(PluginStoreError::DownloadStatus {
                url,
                status: reply.status,
            });
        }
        Ok(reply.body)
    }
}

#[doc = r" A plugin's manifest as its source serves it now, before its component is downloaded."]
pub struct RemotePlugin {
    source: PluginSource,
    fetcher: Fetcher,
    manifest: Manifest,
    manifest_text: Vec<u8>,
}

impl RemotePlugin {
    #[doc = r" The served manifest: id, version and the origins the plugin may contact."]
    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    #[doc = "Downloads needed files, verifies signatures and validates the package without installing it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError`] when the component cannot be downloaded, is not a success"]
    #[doc = r" response, or is refused by the sandbox."]
    pub fn download(self) -> Result<PluginPackage, PluginStoreError> {
        let has_component = self.manifest.kind() != PluginKind::CsvTemplate;
        let component = has_component
            .then(|| self.download_component())
            .transpose()?;
        let need_component_sig = has_component && self.manifest.component_sha256().is_none();
        let signatures = if self.manifest.publisher().is_some() {
            let signature = |extension: &str| {
                self.source.get(
                    &self.fetcher,
                    &format!("{extension}.{SIGNATURE_EXTENSION}"),
                    MAX_SIGNATURE_BYTES,
                )
            };
            Some(Signatures {
                component: need_component_sig
                    .then(|| signature(COMPONENT_EXTENSION))
                    .transpose()?,
                manifest: signature(MANIFEST_EXTENSION)?,
            })
        } else {
            None
        };
        PluginPackage::new(
            self.manifest,
            self.manifest_text,
            component,
            Some(self.source),
            signatures.as_ref(),
        )
    }

    fn download_component(&self) -> Result<Vec<u8>, PluginStoreError> {
        let Some(url) = self.manifest.component_url() else {
            return self
                .source
                .get(&self.fetcher, COMPONENT_EXTENSION, MAX_COMPONENT_BYTES);
        };
        let target = PluginSource::parse(url)?;
        let limits = Limits::new(
            DOWNLOAD_TIMEOUT,
            MAX_COMPONENT_BYTES,
            Ceiling {
                max_timeout: None,
                max_response_bytes: MAX_COMPONENT_BYTES,
            },
        )
        .map_err(|source| target.download_error(COMPONENT_EXTENSION, source))?;
        let fetcher = Fetcher::new(target.directory.clone(), limits, Tls::WebPki);
        target.get(&fetcher, COMPONENT_EXTENSION, MAX_COMPONENT_BYTES)
    }
}
