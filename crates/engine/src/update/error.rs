#![doc = "Errors raised while resolving, verifying, downloading, extracting or installing a Clams CLI update."]

use std::path::PathBuf;

#[doc = "Why checking or applying a Clams CLI release update failed."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[doc = "The requested release version or tag is not a canonical semantic version."]
    #[error("invalid release version `{value}`; expected a version such as 2.1.0 or v2.1.0")]
    InvalidVersion {
        #[doc = "Raw version text supplied by the caller or release server."]
        value: String,
    },
    #[doc = "The release base URL is not a valid HTTPS (or literal loopback HTTP) URL."]
    #[error("invalid release URL; expected an https:// URL without query, fragment or credentials")]
    InvalidReleaseUrl,
    #[doc = "The release signing key is not a valid minisign public key."]
    #[error("invalid release key; expected a minisign public key")]
    InvalidReleaseKey,
    #[doc = "This operating system, CPU architecture or ABI has no prebuilt Clams release archive."]
    #[error(
        "no prebuilt Clams release archive is published for {os}/{arch} ({abi}); build from source instead"
    )]
    UnsupportedPlatform {
        #[doc = "Compiled operating system name."]
        os: &'static str,
        #[doc = "Compiled CPU architecture name."]
        arch: &'static str,
        #[doc = "Compiled target environment/ABI name."]
        abi: &'static str,
    },
    #[doc = "An automatic update resolved to a version older than the running binary."]
    #[error(
        "latest release {available} is older than running clams {current}; pass `clams update {available}` explicitly to downgrade"
    )]
    AutomaticRollback {
        #[doc = "Version of the currently running Clams binary."]
        current: String,
        #[doc = "Older version returned by the latest release lookup."]
        available: String,
    },
    #[doc = "An HTTP request to the release server failed."]
    #[error("could not fetch {url}: {source}")]
    Download {
        #[doc = "URL whose request failed."]
        url: String,
        #[doc = "Underlying bounded HTTP transport failure."]
        #[source]
        source: clams_http::Error,
    },
    #[doc = "The release server returned an unexpected HTTP status."]
    #[error("release server returned HTTP {status} for {url}")]
    DownloadStatus {
        #[doc = "URL that returned the non-success status."]
        url: String,
        #[doc = "HTTP status code returned."]
        status: u16,
    },
    #[doc = "A redirect while resolving or downloading a release was invalid or unsafe."]
    #[error("invalid redirect from {url}: {reason}")]
    Redirect {
        #[doc = "URL that produced the rejected redirect."]
        url: String,
        #[doc = "Why the redirect was rejected."]
        reason: String,
    },
    #[doc = "The user cancelled the update before completion."]
    #[error("update cancelled")]
    Cancelled,
    #[doc = "The signed release manifest was missing required fields or contradicted the requested release."]
    #[error("invalid release manifest from {url}: {reason}")]
    Manifest {
        #[doc = "Manifest URL."]
        url: String,
        #[doc = "What failed manifest validation."]
        reason: String,
    },
    #[doc = "The detached minisign signature on `dist-manifest.json` was missing, invalid or for another release."]
    #[error("release {tag} signature verification failed: {reason}")]
    Signature {
        #[doc = "Release tag whose signature failed verification."]
        tag: String,
        #[doc = "Why verification failed."]
        reason: String,
    },
    #[doc = "The downloaded archive did not match the SHA-256 recorded in the signed manifest."]
    #[error(
        "checksum mismatch for {artifact}: expected {expected}, got {actual}; nothing was installed"
    )]
    ChecksumMismatch {
        #[doc = "Archive file name."]
        artifact: String,
        #[doc = "Expected lowercase SHA-256 digest from the signed manifest."]
        expected: String,
        #[doc = "Actual SHA-256 digest of the downloaded bytes."]
        actual: String,
    },
    #[doc = "The verified release archive could not be unpacked or did not contain a single Clams executable."]
    #[error("could not extract Clams binary from {artifact}: {reason}")]
    Archive {
        #[doc = "Archive file name."]
        artifact: String,
        #[doc = "Why extraction failed."]
        reason: String,
    },
    #[doc = "The running executable path could not be resolved to an updatable file location."]
    #[error("cannot determine install path for clams: {reason}")]
    InstallPath {
        #[doc = "Why the target executable path could not be resolved."]
        reason: String,
    },
    #[doc = "A filesystem operation failed while staging or replacing the Clams binary."]
    #[error("could not {action} {}: {source}", path.display())]
    Io {
        #[doc = "Verb describing the failed filesystem operation."]
        action: &'static str,
        #[doc = "Path involved in the failed operation."]
        path: PathBuf,
        #[doc = "Underlying OS error."]
        #[source]
        source: std::io::Error,
    },
}

impl UpdateError {
    pub(super) fn io(
        action: &'static str,
        path: &std::path::Path,
    ) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::Io {
            action,
            path,
            source,
        }
    }
}
