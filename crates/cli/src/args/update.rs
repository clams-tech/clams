#![doc = "Arguments and environment defaults of the `update` command."]

use clams_engine::plugins::{CLAMS_PUBLISHER_KEY, PublisherKey};
use clams_engine::update::{
    DEFAULT_RELEASE_URL, RELEASE_KEY_ENV, RELEASE_URL_ENV, ReleaseSource, ReleaseVersion,
    parse_release_key,
};

use super::Args;
use crate::args::removal::ConfirmArgs;
use crate::storage::CliResult;

#[doc = "Help text appended to `clams update --help`."]
pub(crate) const AFTER_HELP: &str = "\
Examples:
  clams update --dry-run
  clams update
  clams update 2.1.0 --yes --json

Checks the latest GitHub Release at https://github.com/clams-tech/clams/releases (or CLAMS_RELEASE_URL when set) unless VERSION names an exact release such as 2.1.0 or v2.1.0. Automatic updates without VERSION reject releases older than the running binary; pass VERSION explicitly to pin or downgrade. When already on the resolved version, exits 0 with status=unchanged without downloading or prompting. Otherwise downloads dist-manifest.json and dist-manifest.json.minisig, verifies the minisign signature with the Clams release public key (or CLAMS_RELEASE_KEY when set) and trusted comment `clams-release v<VERSION>`, checks the target archive's SHA-256 digest, extracts clams (clams.exe on Windows) and atomically replaces the running binary. Updating asks you to type yes at an interactive terminal; scripts, input without a terminal and --json require --yes. --dry-run (-n) verifies the signed release manifest and reports what would change without downloading the binary or prompting. No book is opened. JSON uses schema clams.update.v1 with current_version, target_version, tag, target, artifact, sha256 (null when already up to date), install_path, release_url, signer and status (applied, unchanged or dry_run, with dry_run and would_change). Results go to stdout and errors to stderr. Exit 0 means updated, up to date or validated; 1 means network, signature, checksum, extraction, install or confirmation failure; 2 means invalid arguments; 130 means interrupted by Ctrl-C.";

#[derive(Args)]
pub(crate) struct UpdateArgs {
    #[doc = "Specific release version to install (such as 2.1.0 or v2.1.0). Omit for the latest release."]
    #[arg(value_name = "VERSION")]
    pub target: Option<ReleaseVersion>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[doc = "The release base URL: `CLAMS_RELEASE_URL` when nonempty, else GitHub Releases for `clams-tech/clams`."]
pub(crate) fn release_source() -> CliResult<ReleaseSource> {
    let url = env_or_default(RELEASE_URL_ENV, DEFAULT_RELEASE_URL);
    Ok(ReleaseSource::parse(&url)?)
}

#[doc = "The release signing key: `CLAMS_RELEASE_KEY` when nonempty, else the compiled-in Clams publisher key."]
pub(crate) fn release_key() -> CliResult<PublisherKey> {
    let key = env_or_default(RELEASE_KEY_ENV, CLAMS_PUBLISHER_KEY);
    Ok(parse_release_key(&key)?)
}

fn env_or_default(name: &str, default: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        Ok(_) => default.to_owned(),
        Err(std::env::VarError::NotPresent | std::env::VarError::NotUnicode(_)) => {
            default.to_owned()
        }
    }
}
