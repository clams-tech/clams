#![doc = "Minisign verification and cargo-dist manifest parsing for Clams releases."]

use std::collections::BTreeMap;

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

use crate::plugins::PublisherKey;

use super::UpdateError;
use super::target::{ReleaseTarget, ReleaseVersion};

#[doc = "Name of the cargo-dist release manifest attached to each GitHub Release."]
pub(super) const MANIFEST_NAME: &str = "dist-manifest.json";
#[doc = "Name of the detached minisign signature of `dist-manifest.json`."]
pub(super) const MANIFEST_SIGNATURE_NAME: &str = "dist-manifest.json.minisig";
#[doc = "Largest `dist-manifest.json` accepted, in bytes."]
pub const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
#[doc = "Largest detached minisign signature file accepted, in bytes."]
pub(super) const MAX_SIGNATURE_BYTES: usize = 4096;

#[doc = "Verified release artifact metadata extracted from a signed `dist-manifest.json`."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VerifiedArtifact {
    pub(super) version: ReleaseVersion,
    pub(super) tag: String,
    pub(super) artifact_name: String,
    pub(super) sha256: String,
}

#[derive(Deserialize)]
struct DistManifest {
    announcement_tag: Option<String>,
    #[serde(default)]
    releases: Vec<DistRelease>,
    #[serde(default)]
    artifacts: BTreeMap<String, DistArtifact>,
}

#[derive(Deserialize)]
struct DistRelease {
    app_name: String,
    app_version: String,
}

#[derive(Deserialize)]
struct DistArtifact {
    kind: Option<String>,
    #[serde(default)]
    target_triples: Vec<String>,
    checksums: Option<DistChecksums>,
}

#[derive(Deserialize)]
struct DistChecksums {
    sha256: Option<String>,
}

#[doc = "Parses a minisign release public key without echoing invalid input in the error."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`UpdateError::InvalidReleaseKey`] when `raw` is not a valid minisign public key."]
pub fn parse_release_key(raw: &str) -> Result<PublisherKey, UpdateError> {
    PublisherKey::parse(raw.trim()).or(Err(UpdateError::InvalidReleaseKey))
}

#[doc = "The exact trusted comment every release manifest signature for `tag` must carry."]
#[must_use]
pub fn trusted_comment(tag: &str) -> String {
    format!("clams-release {tag}")
}

#[doc = "Verifies `signature_bytes` over `manifest_bytes` using `signer` and extracts the checksum for `target`."]
pub(super) fn verify_manifest(
    manifest_url: &str,
    expected_tag: &str,
    target: ReleaseTarget,
    signer: &PublisherKey,
    manifest_bytes: &[u8],
    signature_bytes: &[u8],
) -> Result<VerifiedArtifact, UpdateError> {
    verify_signature(expected_tag, signer, manifest_bytes, signature_bytes)?;
    parse_verified_manifest(manifest_url, expected_tag, target, manifest_bytes)
}

fn verify_signature(
    expected_tag: &str,
    signer: &PublisherKey,
    manifest_bytes: &[u8],
    signature_bytes: &[u8],
) -> Result<(), UpdateError> {
    let rejected = |reason: String| UpdateError::Signature {
        tag: expected_tag.to_owned(),
        reason,
    };
    let key = PublicKey::from_base64(signer.as_str())
        .map_err(|error| rejected(format!("release public key is invalid: {error}")))?;
    let text = std::str::from_utf8(signature_bytes)
        .map_err(|error| rejected(format!("signature is not UTF-8 text: {error}")))?;
    let signature = Signature::decode(text)
        .map_err(|error| rejected(format!("signature is not a valid minisign file: {error}")))?;
    key.verify(manifest_bytes, &signature, false)
        .map_err(|error| rejected(format!("signature does not verify: {error}")))?;
    let expected = trusted_comment(expected_tag);
    if signature.trusted_comment() != expected {
        return Err(rejected(format!(
            "signature trusted comment is `{}` instead of `{expected}`",
            signature.trusted_comment()
        )));
    }
    Ok(())
}

fn parse_verified_manifest(
    manifest_url: &str,
    expected_tag: &str,
    target: ReleaseTarget,
    manifest_bytes: &[u8],
) -> Result<VerifiedArtifact, UpdateError> {
    let invalid = |reason: String| UpdateError::Manifest {
        url: manifest_url.to_owned(),
        reason,
    };
    let parsed: DistManifest = serde_json::from_slice(manifest_bytes)
        .map_err(|error| invalid(format!("JSON could not be parsed: {error}")))?;
    let tag = parsed
        .announcement_tag
        .ok_or_else(|| invalid("missing announcement_tag".to_owned()))?;
    if tag != expected_tag {
        return Err(invalid(format!(
            "announcement_tag `{tag}` does not match requested release `{expected_tag}`"
        )));
    }
    let version = ReleaseVersion::from_tag(&tag)?;
    let release = parsed
        .releases
        .iter()
        .find(|entry| entry.app_name == "clams-cli")
        .ok_or_else(|| invalid("manifest does not contain a `clams-cli` release".to_owned()))?;
    if release.app_version != version.to_string() {
        return Err(invalid(format!(
            "clams-cli app_version `{}` does not match tag `{tag}`",
            release.app_version
        )));
    }
    let artifact_name = target.archive_name();
    let artifact = parsed.artifacts.get(artifact_name).ok_or_else(|| {
        invalid(format!(
            "manifest does not list archive `{artifact_name}` for target `{target}`"
        ))
    })?;
    if artifact.kind.as_deref() != Some("executable-zip") {
        return Err(invalid(format!(
            "artifact `{artifact_name}` is not an executable-zip archive"
        )));
    }
    if !artifact
        .target_triples
        .iter()
        .any(|triple| triple == target.as_str())
    {
        return Err(invalid(format!(
            "artifact `{artifact_name}` does not list target `{target}`"
        )));
    }
    let raw_sha256 = artifact
        .checksums
        .as_ref()
        .and_then(|checksums| checksums.sha256.as_deref())
        .ok_or_else(|| invalid(format!("artifact `{artifact_name}` has no sha256 checksum")))?;
    let sha256 = validate_sha256(raw_sha256)
        .map_err(|reason| invalid(format!("artifact `{artifact_name}` {reason}")))?;
    Ok(VerifiedArtifact {
        version,
        tag,
        artifact_name: artifact_name.to_owned(),
        sha256,
    })
}

fn validate_sha256(raw: &str) -> Result<String, &'static str> {
    if raw.len() != 64 || !raw.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("has an invalid sha256 digest");
    }
    Ok(raw.to_ascii_lowercase())
}
