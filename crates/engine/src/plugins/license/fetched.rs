#![doc = r" Fetches an installed plugin's license for one tax year or the current period and stores it beside the plugin, replacing any stored for the same term."]

use std::path::Path;

use clams_journal::plugin::PluginId;
use clams_plugin_host::LicenseScope;

use super::{LicenseFetchError, LicenseTerm, fetch_license, store_license};
use crate::plugins::PluginStoreError;
use crate::plugins::installed::installed;

#[doc = r" A license fetched and stored."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedLicense {
    #[doc = r" The license server it came from."]
    pub server: String,
    #[doc = r" What one license of the plugin covers."]
    pub scope: LicenseScope,
    #[doc = r" The license fetched."]
    pub term: LicenseTerm,
    #[doc = r" Whether it replaced a stored license for the same term."]
    pub replaced: bool,
}

#[doc = r" Fetches the license of `plugin`, installed in `directory`, for `tax_year` (required for a"]
#[doc = r" `tax-year` scope, refused for a `period` scope) from the license server its manifest names,"]
#[doc = r" sending `key` to that server alone, and stores it. The key is never stored."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`LicenseFetchError::Store`] for a plugin that is not installed or a license that"]
#[doc = r" cannot be written, [`LicenseFetchError::Unlicensed`] when its manifest declares no"]
#[doc = r" `[license]`, a tax year that does not suit its scope, and the errors of [`fetch_license`]."]
#[doc = r" Nothing is sent or stored on a refusal before the request."]
pub fn fetch_plugin_license(
    directory: &Path,
    plugin: &PluginId,
    tax_year: Option<i32>,
    key: &[u8],
) -> Result<FetchedLicense, LicenseFetchError> {
    let (manifest, _) =
        installed(directory, plugin)?.ok_or_else(|| PluginStoreError::NotInstalled {
            plugin: plugin.clone(),
        })?;
    let requirement = manifest
        .license()
        .ok_or_else(|| LicenseFetchError::Unlicensed {
            plugin: plugin.clone(),
        })?;
    let term = LicenseTerm::requested(plugin, requirement.scope(), tax_year)?;
    let license = fetch_license(requirement, key, plugin, term)?;
    let replaced = store_license(directory, plugin, term, &license)?;
    Ok(FetchedLicense {
        server: requirement.server().to_string(),
        scope: requirement.scope(),
        term,
        replaced,
    })
}
