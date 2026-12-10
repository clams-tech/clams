#![doc = "Self-update of the Clams CLI from signed GitHub Releases: version resolution, minisign manifest verification, bounded archive download, SHA-256 verification, extraction and atomic binary replacement."]

mod archive;
mod error;
mod fetch;
mod install;
mod manifest;
mod target;

use std::path::{Path, PathBuf};

use clams_ledger::CancellationToken;

use crate::plugins::{PublisherKey, sha256_hex};

pub use archive::{MAX_ARCHIVE_BYTES, MAX_BINARY_BYTES};
pub use error::UpdateError;
pub use fetch::ReleaseSource;
pub use install::current_install_path;
pub use manifest::{MAX_MANIFEST_BYTES, parse_release_key, trusted_comment};
pub use target::{ReleaseTarget, ReleaseVersion, UpdateKind, UpdateSelection};

#[doc = "Default GitHub Releases base URL for Clams."]
pub const DEFAULT_RELEASE_URL: &str = "https://github.com/clams-tech/clams/releases";
#[doc = "Environment variable overriding [`DEFAULT_RELEASE_URL`]."]
pub const RELEASE_URL_ENV: &str = "CLAMS_RELEASE_URL";
#[doc = "Environment variable overriding the compiled-in minisign release public key."]
pub const RELEASE_KEY_ENV: &str = "CLAMS_RELEASE_KEY";

#[doc = "Inputs required to check for and plan a Clams binary update."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateRequest {
    source: ReleaseSource,
    signer: PublisherKey,
    selection: UpdateSelection,
    current_version: ReleaseVersion,
    target: ReleaseTarget,
    install_path: PathBuf,
}

impl UpdateRequest {
    #[doc = "Constructs an update check request from validated inputs."]
    #[must_use]
    pub const fn new(
        source: ReleaseSource,
        signer: PublisherKey,
        selection: UpdateSelection,
        current_version: ReleaseVersion,
        target: ReleaseTarget,
        install_path: PathBuf,
    ) -> Self {
        Self {
            source,
            signer,
            selection,
            current_version,
            target,
            install_path,
        }
    }
}

#[doc = "A resolved and (when changing versions) cryptographically verified Clams update plan."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdatePlan {
    source: ReleaseSource,
    signer: PublisherKey,
    current_version: ReleaseVersion,
    target_version: ReleaseVersion,
    tag: String,
    target: ReleaseTarget,
    artifact: String,
    sha256: Option<String>,
    install_path: PathBuf,
    release_url: String,
    download_url: String,
    kind: UpdateKind,
}

impl UpdatePlan {
    #[doc = "Version of the currently running Clams binary."]
    #[must_use]
    pub const fn current_version(&self) -> &ReleaseVersion {
        &self.current_version
    }

    #[doc = "Resolved target release version."]
    #[must_use]
    pub const fn target_version(&self) -> &ReleaseVersion {
        &self.target_version
    }

    #[doc = "Canonical release tag, such as `v2.1.0`."]
    #[must_use]
    pub fn tag(&self) -> &str {
        &self.tag
    }

    #[doc = "Prebuilt target triple selected for this machine."]
    #[must_use]
    pub const fn target(&self) -> ReleaseTarget {
        self.target
    }

    #[doc = "Release archive asset name."]
    #[must_use]
    pub fn artifact(&self) -> &str {
        &self.artifact
    }

    #[doc = "Verified lowercase SHA-256 digest of the archive, or `None` when already up to date."]
    #[must_use]
    pub fn sha256(&self) -> Option<&str> {
        self.sha256.as_deref()
    }

    #[doc = "Executable path that applying this plan replaces."]
    #[must_use]
    pub fn install_path(&self) -> &Path {
        &self.install_path
    }

    #[doc = "Human-facing release URL for the resolved tag."]
    #[must_use]
    pub fn release_url(&self) -> &str {
        &self.release_url
    }

    #[doc = "Minisign public key that authenticated the release manifest."]
    #[must_use]
    pub const fn signer(&self) -> &PublisherKey {
        &self.signer
    }

    #[doc = "Whether this plan is up to date, an upgrade, or an explicit downgrade."]
    #[must_use]
    pub const fn kind(&self) -> UpdateKind {
        self.kind
    }

    #[doc = "Whether applying this plan replaces the installed binary."]
    #[must_use]
    pub const fn would_change(&self) -> bool {
        self.kind.would_change()
    }
}

#[doc = "Resolves the target release and, whenever it differs from the running version, downloads and minisign-verifies `dist-manifest.json` without modifying disk."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`UpdateError`] on network failure, automatic downgrade, invalid signature, missing platform archive or cancellation."]
pub fn plan_update(
    request: &UpdateRequest,
    cancellation: &CancellationToken,
) -> Result<UpdatePlan, UpdateError> {
    let (target_version, automatic) = match &request.selection {
        UpdateSelection::Latest => (
            fetch::resolve_latest_version(&request.source, cancellation)?,
            true,
        ),
        UpdateSelection::Exact(version) => (version.clone(), false),
    };
    let kind = match target_version.cmp(&request.current_version) {
        std::cmp::Ordering::Equal => UpdateKind::UpToDate,
        std::cmp::Ordering::Greater => UpdateKind::Upgrade,
        std::cmp::Ordering::Less => {
            if automatic {
                return Err(UpdateError::AutomaticRollback {
                    current: request.current_version.to_string(),
                    available: target_version.to_string(),
                });
            }
            UpdateKind::Downgrade
        }
    };
    let tag = target_version.as_tag();
    let release_url = request.source.tag_url(&tag);
    if !kind.would_change() {
        let artifact = request.target.archive_name().to_owned();
        let download_url = request.source.download_url(&tag, &artifact);
        return Ok(UpdatePlan {
            source: request.source.clone(),
            signer: request.signer.clone(),
            current_version: request.current_version.clone(),
            target_version,
            tag,
            target: request.target,
            artifact,
            sha256: None,
            install_path: request.install_path.clone(),
            release_url,
            download_url,
            kind,
        });
    }
    let manifest_url = request.source.download_url(&tag, manifest::MANIFEST_NAME);
    let sig_url = request
        .source
        .download_url(&tag, manifest::MANIFEST_SIGNATURE_NAME);
    let manifest_bytes = fetch::get_bytes(
        &manifest_url,
        request.source.allows_loopback_http(),
        MAX_MANIFEST_BYTES,
        fetch::METADATA_TIMEOUT,
        cancellation,
    )?;
    let signature_bytes = fetch::get_bytes(
        &sig_url,
        request.source.allows_loopback_http(),
        manifest::MAX_SIGNATURE_BYTES,
        fetch::METADATA_TIMEOUT,
        cancellation,
    )?;
    let verified = manifest::verify_manifest(
        &manifest_url,
        &tag,
        request.target,
        &request.signer,
        &manifest_bytes,
        &signature_bytes,
    )?;
    let download_url = request
        .source
        .download_url(&verified.tag, &verified.artifact_name);
    Ok(UpdatePlan {
        source: request.source.clone(),
        signer: request.signer.clone(),
        current_version: request.current_version.clone(),
        target_version: verified.version,
        tag: verified.tag,
        target: request.target,
        artifact: verified.artifact_name,
        sha256: Some(verified.sha256),
        install_path: request.install_path.clone(),
        release_url,
        download_url,
        kind,
    })
}

#[doc = "Downloads the verified release archive, checks its SHA-256 digest, extracts the Clams binary and atomically replaces `plan.install_path()`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`UpdateError`] if the install directory is not writable, download fails, SHA-256 mismatches, archive extraction fails, replacement fails or the operation is cancelled."]
pub fn apply_update(
    plan: &UpdatePlan,
    cancellation: &CancellationToken,
) -> Result<(), UpdateError> {
    if !plan.would_change() {
        return Ok(());
    }
    let expected_sha256 = plan
        .sha256
        .as_deref()
        .ok_or_else(|| UpdateError::Manifest {
            url: plan.download_url.clone(),
            reason: "verified plan has no archive checksum".to_owned(),
        })?;
    let archive_bytes = fetch::get_bytes(
        &plan.download_url,
        plan.source.allows_loopback_http(),
        MAX_ARCHIVE_BYTES,
        fetch::ARCHIVE_TIMEOUT,
        cancellation,
    )?;
    let actual_sha256 = sha256_hex(&archive_bytes);
    if actual_sha256 != expected_sha256 {
        return Err(UpdateError::ChecksumMismatch {
            artifact: plan.artifact.clone(),
            expected: expected_sha256.to_owned(),
            actual: actual_sha256,
        });
    }
    let binary_bytes = archive::extract_binary(plan.target, &archive_bytes)?;
    let staged = install::StagedBinary::create_beside(&plan.install_path)?;
    staged.write_and_replace(&plan.install_path, &binary_bytes)
}
