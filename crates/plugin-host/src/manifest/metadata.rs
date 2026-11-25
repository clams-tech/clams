#![doc = r" Optional human metadata and versioned component source fields in a plugin manifest."]

use url::{Host, Url};

use super::{ManifestError, PluginKind};

#[doc = r" Maximum bytes of a manifest's display `name`."]
const MAX_NAME_BYTES: usize = 128;
#[doc = r" Maximum bytes of a manifest's `description`."]
const MAX_DESCRIPTION_BYTES: usize = 512;
#[doc = r" Maximum bytes of a manifest's `author`."]
const MAX_AUTHOR_BYTES: usize = 128;
#[doc = r" Maximum bytes of a manifest's `homepage` URL."]
pub(super) const MAX_HOMEPAGE_BYTES: usize = 256;
#[doc = r" Maximum bytes of a connector manifest's `credential_help`."]
const MAX_CREDENTIAL_HELP_BYTES: usize = 512;
#[doc = r" Maximum bytes of a manifest's `component_url`."]
pub(super) const MAX_COMPONENT_URL_BYTES: usize = 512;
#[doc = r" Hex length of a SHA-256 digest."]
pub(super) const SHA256_HEX_LEN: usize = 64;

#[doc = r" Raw optional metadata and component source fields deserialized from TOML."]
pub(super) struct RawMetadata {
    pub(super) name: Option<String>,
    pub(super) description: Option<String>,
    pub(super) author: Option<String>,
    pub(super) homepage: Option<String>,
    pub(super) credential_help: Option<String>,
    pub(super) component_sha256: Option<String>,
    pub(super) component_url: Option<String>,
}

#[doc = r" Validated optional human metadata and component source fields."]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ManifestMetadata {
    pub(super) name: Option<String>,
    pub(super) description: Option<String>,
    pub(super) author: Option<String>,
    pub(super) homepage: Option<String>,
    pub(super) credential_help: Option<String>,
    pub(super) component_sha256: Option<String>,
    pub(super) component_url: Option<String>,
}

fn validate_text(
    value: Option<String>,
    max: usize,
    field: &'static str,
) -> Result<Option<String>, ManifestError> {
    let Some(text) = value else {
        return Ok(None);
    };
    if text.trim().is_empty() || text.len() > max || text.chars().any(char::is_control) {
        return Err(ManifestError::MetadataText { field, max });
    }
    Ok(Some(text))
}

fn validate_homepage(value: Option<String>) -> Result<Option<String>, ManifestError> {
    let Some(text) = value else {
        return Ok(None);
    };
    let rejected = || ManifestError::Homepage(text.clone());
    if text.len() > MAX_HOMEPAGE_BYTES {
        return Err(rejected());
    }
    let url = Url::parse(&text).or(Err(rejected()))?;
    if url.scheme() == "https"
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
    {
        Ok(Some(text))
    } else {
        Err(rejected())
    }
}

fn validate_sha256(value: Option<String>) -> Result<Option<String>, ManifestError> {
    let Some(text) = value else {
        return Ok(None);
    };
    let valid = text.len() == SHA256_HEX_LEN
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if valid {
        Ok(Some(text))
    } else {
        Err(ManifestError::ComponentSha256)
    }
}

fn is_literal_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(_)) | None => false,
    }
}

fn validate_component_url(value: Option<String>) -> Result<Option<String>, ManifestError> {
    let Some(text) = value else {
        return Ok(None);
    };
    let rejected = || ManifestError::ComponentUrl(text.clone());
    if text.len() > MAX_COMPONENT_URL_BYTES {
        return Err(rejected());
    }
    let url = Url::parse(&text).or(Err(rejected()))?;
    let scheme_ok =
        url.scheme() == "https" || (url.scheme() == "http" && is_literal_loopback(&url));
    let file = url.path().rsplit_once('/').map(|(_, file)| file);
    let wasm_file = file
        .and_then(|file| file.strip_suffix(".wasm"))
        .is_some_and(|stem| !stem.is_empty() && !stem.contains(['?', '#', '%']));
    if scheme_ok
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && wasm_file
    {
        Ok(Some(text))
    } else {
        Err(rejected())
    }
}

pub(super) fn parse(raw: RawMetadata, kind: PluginKind) -> Result<ManifestMetadata, ManifestError> {
    if raw.credential_help.is_some() && kind != PluginKind::Connector {
        return Err(ManifestError::ConnectorCredentialHelp);
    }
    if kind == PluginKind::CsvTemplate {
        if raw.component_sha256.is_some() {
            return Err(ManifestError::CsvTemplateKey("component_sha256"));
        }
        if raw.component_url.is_some() {
            return Err(ManifestError::CsvTemplateKey("component_url"));
        }
    }
    Ok(ManifestMetadata {
        name: validate_text(raw.name, MAX_NAME_BYTES, "name")?,
        description: validate_text(raw.description, MAX_DESCRIPTION_BYTES, "description")?,
        author: validate_text(raw.author, MAX_AUTHOR_BYTES, "author")?,
        homepage: validate_homepage(raw.homepage)?,
        credential_help: validate_text(
            raw.credential_help,
            MAX_CREDENTIAL_HELP_BYTES,
            "credential_help",
        )?,
        component_sha256: validate_sha256(raw.component_sha256)?,
        component_url: validate_component_url(raw.component_url)?,
    })
}
