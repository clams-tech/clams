#![doc = r" Plugin release signatures: minisign signatures of a plugin's component and manifest by the publisher key its manifest names, each with the trusted comment `clams-plugin <id> <version>`, and the rules that pin an installed plugin to its publisher."]

use std::fmt;

use clams_journal::plugin::PluginId;
use clams_plugin_host::Manifest;
use minisign_verify::{PublicKey, Signature};
use sha2::{Digest as _, Sha256};

use super::PluginStoreError;

#[doc = r" The minisign public key Clams signs its official releases and plugin registry packages with."]
pub const CLAMS_PUBLISHER_KEY: &str = "RWSFqVu41UN9chx9JQEE/3VXIfEqUJcjGZwitpTcOcrE52bh1VmU5ozR";
#[doc = r" Extension appended to a signed file's name for its detached minisign signature."]
pub const SIGNATURE_EXTENSION: &str = "minisig";
#[doc = r" Largest signature file accepted, in bytes."]
pub(super) const MAX_SIGNATURE_BYTES: usize = 4096;

#[doc = r" A publisher's minisign public key, in the base64 form `minisign` prints."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublisherKey(String);

impl PublisherKey {
    #[doc = r" Parses a minisign public key."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError::PublisherKey`] for text that is not a minisign Ed25519 public key."]
    pub fn parse(text: &str) -> Result<Self, PluginStoreError> {
        PublicKey::from_base64(text).map_err(|source| PluginStoreError::PublisherKey {
            key: text.to_owned(),
            reason: source.to_string(),
        })?;
        Ok(Self(text.to_owned()))
    }

    #[doc = r" The key's base64 text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PublisherKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[doc = r" Who signed a plugin package."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signer {
    #[doc = r" Its manifest names no publisher, so nothing is verified."]
    Unsigned,
    #[doc = r" The manifest and any component carry valid signatures by this publisher key."]
    Publisher(PublisherKey),
}

impl Signer {
    #[doc = r" The signer `manifest` claims, before any signature is checked: its publisher, if any."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginStoreError::PublisherKey`] when the publisher is not a minisign key."]
    pub fn claimed(manifest: &Manifest) -> Result<Self, PluginStoreError> {
        manifest.publisher().map_or(Ok(Self::Unsigned), |key| {
            PublisherKey::parse(key).map(Self::Publisher)
        })
    }
}

impl fmt::Display for Signer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsigned => formatter.write_str("unsigned"),
            Self::Publisher(key) => write!(formatter, "signed by {key}"),
        }
    }
}

#[doc = r" The detached signature texts of a package's component and manifest."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Signatures {
    pub(super) component: Option<Vec<u8>>,
    pub(super) manifest: Vec<u8>,
}

#[doc = r" The trusted comment every signature of `manifest`'s release must carry."]
fn trusted_comment(manifest: &Manifest) -> String {
    format!("clams-plugin {} {}", manifest.id(), manifest.version())
}

#[doc = r" Checks that `signature` signs `bytes` with `key` and names this release."]
fn check(
    manifest: &Manifest,
    key: &PublicKey,
    file: &str,
    bytes: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    let text = std::str::from_utf8(signature)
        .map_err(|error| format!("the {file} signature is not text: {error}"))?;
    let signature = Signature::decode(text)
        .map_err(|error| format!("the {file} signature is not a minisign signature: {error}"))?;
    key.verify(bytes, &signature, false)
        .map_err(|error| format!("the {file} signature does not verify: {error}"))?;
    let expected = trusted_comment(manifest);
    if signature.trusted_comment() != expected {
        return Err(format!(
            "the {file} signature is for {}, not {expected}",
            signature.trusted_comment()
        ));
    }
    Ok(())
}

fn hex_char(nibble: u8) -> char {
    if nibble < 10 {
        char::from(b'0'.saturating_add(nibble))
    } else {
        char::from(b'a'.saturating_add(nibble.saturating_sub(10)))
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push(hex_char(byte >> 4));
        hex.push(hex_char(byte & 0x0f));
    }
    hex
}

#[doc = r" Verifies a package: checks `component_sha256` whenever present; unsigned when its manifest names no publisher; otherwise a manifest signature and, for a component without `component_sha256`, its signature must be present and valid for the publisher key and name this plugin id and version."]
pub(super) fn verify(
    manifest: &Manifest,
    manifest_text: &[u8],
    component: Option<&[u8]>,
    signatures: Option<&Signatures>,
) -> Result<Signer, PluginStoreError> {
    if let (Some(expected), Some(bytes)) = (manifest.component_sha256(), component) {
        let actual = sha256_hex(bytes);
        if actual != expected {
            return Err(PluginStoreError::ComponentDigest {
                plugin: manifest.id().clone(),
                expected: expected.to_owned(),
                actual,
            });
        }
    }
    let signer = Signer::claimed(manifest)?;
    let Signer::Publisher(publisher) = &signer else {
        return Ok(signer);
    };
    let rejected = |reason: String| PluginStoreError::Signature {
        plugin: manifest.id().clone(),
        reason,
    };
    let signatures = signatures.ok_or_else(|| {
        rejected(format!(
            "its manifest names publisher {publisher} but no .{SIGNATURE_EXTENSION} signatures were found beside the files"
        ))
    })?;
    let key =
        PublicKey::from_base64(publisher.as_str()).map_err(|error| rejected(error.to_string()))?;
    if let Some(component) = component {
        if let Some(signature) = signatures.component.as_deref() {
            check(manifest, &key, "component", component, signature).map_err(rejected)?;
        } else if manifest.component_sha256().is_none() {
            return Err(rejected(
                "its signed component has no detached signature".to_owned(),
            ));
        }
    }
    check(
        manifest,
        &key,
        "manifest",
        manifest_text,
        &signatures.manifest,
    )
    .map_err(rejected)?;
    Ok(signer)
}

#[doc = r" Admits `signer` for `plugin`: it must be `required` when a source demands a publisher, such as"]
#[doc = r" the Clams plugin registry, and the `pinned` publisher of an installed plugin once it has one."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError::PublisherRequired`] or [`PluginStoreError::PublisherChanged`]."]
pub fn admit(
    plugin: &PluginId,
    signer: &Signer,
    pinned: Option<&PublisherKey>,
    required: Option<&PublisherKey>,
) -> Result<(), PluginStoreError> {
    let signed_by = |key: &PublisherKey| matches!(signer, Signer::Publisher(found) if found == key);
    if let Some(required) = required
        && !signed_by(required)
    {
        return Err(PluginStoreError::PublisherRequired {
            plugin: plugin.clone(),
            required: required.clone(),
            found: signer.to_string(),
        });
    }
    if let Some(pinned) = pinned
        && !signed_by(pinned)
    {
        return Err(PluginStoreError::PublisherChanged {
            plugin: plugin.clone(),
            pinned: pinned.clone(),
            found: signer.to_string(),
        });
    }
    Ok(())
}
