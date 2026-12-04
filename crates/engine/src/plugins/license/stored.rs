#![doc = r" The licenses stored beside an installed plugin: `licenses/tax-year-<yyyy>.license` or `licenses/period.license`, each with its `.minisig` signature, written atomically and read bounded, never verified."]

use std::path::{Path, PathBuf};

use clams_journal::plugin::PluginId;
use clams_plugin_host::{
    License, MAX_LICENSE_MESSAGE_BYTES, MAX_LICENSE_SIGNATURE_BYTES, Manifest,
};

use super::LicenseTerm;
use super::claims::{LicenseClaims, LicenseValidity, parse_license_claims};
use crate::plugins::files::{plugin_directory, read_bounded, write_private_replacing};
use crate::plugins::{PluginStoreError, SIGNATURE_EXTENSION};

#[doc = r" Summary of one stored license file on disk with unverified parsed claims for status display."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredLicenseInfo {
    #[doc = r" License term (`period` or `tax-year YYYY`)."]
    pub term: LicenseTerm,
    #[doc = r" Unverified claim fields parsed from the license message, if standard `clams-license v1`."]
    pub claims: Option<LicenseClaims>,
    #[doc = r" Display-only validity classification evaluated against the current time."]
    pub validity: LicenseValidity,
}

#[doc = r" The directory in a plugin's directory that holds its licenses."]
pub const LICENSES_DIRECTORY: &str = "licenses";

#[doc = r" The message and signature files of `plugin`'s license for `term` in `directory`."]
fn paths(directory: &Path, plugin: &PluginId, term: LicenseTerm) -> (PathBuf, PathBuf) {
    let folder = plugin_directory(directory, plugin).join(LICENSES_DIRECTORY);
    let stem = term.file_stem();
    (
        folder.join(format!("{stem}.license")),
        folder.join(format!("{stem}.license.{SIGNATURE_EXTENSION}")),
    )
}

#[doc = r" Stores `license` as `plugin`'s license for `term` in `directory`, the signature first and"]
#[doc = r" the message that completes it last, each by atomic replacement. Returns whether it replaced"]
#[doc = r" a stored license."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError::Io`] when the licenses directory or a file cannot be written."]
pub fn store_license(
    directory: &Path,
    plugin: &PluginId,
    term: LicenseTerm,
    license: &License,
) -> Result<bool, PluginStoreError> {
    let (message, signature) = paths(directory, plugin, term);
    if let Some(folder) = message.parent() {
        std::fs::create_dir_all(folder).map_err(PluginStoreError::io("create", folder))?;
    }
    let replaced = message.is_file();
    write_private_replacing(&signature, license.signature())?;
    write_private_replacing(&message, license.message())?;
    Ok(replaced)
}

#[doc = r" `plugin`'s stored license for `term` in `directory`; `None` when either file is missing."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError`] when a file cannot be read, is too large or is not a license."]
pub fn stored_license(
    directory: &Path,
    plugin: &PluginId,
    term: LicenseTerm,
) -> Result<Option<License>, PluginStoreError> {
    let (message, signature) = paths(directory, plugin, term);
    if !message.is_file() || !signature.is_file() {
        return Ok(None);
    }
    let bytes = read_bounded(&message, MAX_LICENSE_MESSAGE_BYTES)?;
    let text = read_bounded(&signature, MAX_LICENSE_SIGNATURE_BYTES)?;
    License::try_new(bytes, text)
        .map(Some)
        .map_err(|source| PluginStoreError::License {
            path: message,
            source,
        })
}

#[doc = r" The license a call of the plugin `manifest` describes needs, checked for presence only:"]
#[doc = r" `None` when the manifest declares no `[license]`, else the stored license for `tax_year`"]
#[doc = r" under a `tax-year` scope or the period license under a `period` scope."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError::LicenseRequired`], naming the license server and the fetch"]
#[doc = r" command, when the license is not stored, and the errors of [`stored_license`]."]
pub fn required_license(
    directory: &Path,
    manifest: &Manifest,
    tax_year: Option<i32>,
) -> Result<Option<License>, PluginStoreError> {
    let Some(requirement) = manifest.license() else {
        return Ok(None);
    };
    let plugin = manifest.id();
    let term = LicenseTerm::needed(requirement.scope(), tax_year);
    let missing = || PluginStoreError::LicenseRequired {
        plugin: plugin.clone(),
        server: requirement.server().to_string(),
        tax_year: term.and_then(LicenseTerm::tax_year),
    };
    let term = term.ok_or_else(missing)?;
    stored_license(directory, plugin, term)?
        .ok_or_else(missing)
        .map(Some)
}

fn parse_term_filename(name: &str) -> Option<LicenseTerm> {
    let stem = name.strip_suffix(".license")?;
    if stem == "period" {
        return Some(LicenseTerm::Period);
    }
    let year_text = stem.strip_prefix("tax-year-")?;
    let Ok(year) = year_text.parse::<i32>() else {
        return None;
    };
    Some(LicenseTerm::TaxYear(year))
}

#[doc = r" Lists every stored license for `plugin` in `directory` with unverified parsed claims and"]
#[doc = r" display validity evaluated at Unix timestamp `now` (seconds)."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginStoreError`] if the licenses directory or a stored license file cannot be read."]
pub fn list_stored_licenses(
    directory: &Path,
    plugin: &PluginId,
    now: i64,
) -> Result<Vec<StoredLicenseInfo>, PluginStoreError> {
    let folder = plugin_directory(directory, plugin).join(LICENSES_DIRECTORY);
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let mut terms = Vec::new();
    let entries = std::fs::read_dir(&folder).map_err(PluginStoreError::io("read", &folder))?;
    for entry in entries {
        let entry = entry.map_err(PluginStoreError::io("read", &folder))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if let Some(term) = parse_term_filename(&name) {
            terms.push(term);
        }
    }
    terms.sort_by_key(|term| match term {
        LicenseTerm::Period => (0_u8, 0_i32),
        LicenseTerm::TaxYear(year) => (1_u8, *year),
    });
    let mut infos = Vec::with_capacity(terms.len());
    for term in terms {
        let Some(license) = stored_license(directory, plugin, term)? else {
            continue;
        };
        let claims = parse_license_claims(license.message());
        let validity = claims
            .as_ref()
            .map_or(LicenseValidity::Unparsed, |parsed| parsed.validity(now));
        infos.push(StoredLicenseInfo {
            term,
            claims,
            validity,
        });
    }
    Ok(infos)
}
