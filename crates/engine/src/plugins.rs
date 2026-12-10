#![doc = r" Installed connectors, report plugins and data-only CSV templates: package validation, publisher pinning, updates, licenses and loading."]

use std::net::{IpAddr, SocketAddr};

use clams_http::{ApiRoot, Fetcher, Limits, Tls};

mod error;
mod files;
mod installed;
mod license;
mod package;
mod report;
mod signature;
mod source;
mod usage;

pub(crate) fn fetcher(url: &str, root: ApiRoot, limits: Limits) -> Fetcher {
    let client = Fetcher::new(root, limits, Tls::WebPki);
    if is_explicit_loopback(url) {
        client.allow_private_loopback()
    } else {
        client
    }
}

pub(crate) fn is_explicit_loopback(url: &str) -> bool {
    let Some(rest) = url
        .split_once("://")
        .filter(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
        })
        .map(|(_, after_scheme)| after_scheme)
    else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() || authority.contains(['@', '?', '#']) {
        return false;
    }
    if let Ok(socket) = authority.parse::<SocketAddr>() {
        return socket.ip().is_loopback();
    }
    if let Some(inner) = authority
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
    {
        return matches!(inner.parse::<IpAddr>(), Ok(ip) if ip.is_loopback());
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && port.parse::<u16>().is_ok() => host,
        _ => authority,
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        return ip.is_loopback();
    }
    host.trim_end_matches('.').eq_ignore_ascii_case("localhost")
}

pub use clams_plugin_host::{
    License, LicenseRequirement, LicenseScope, LicenseServer, Manifest, OptionDeclaration,
    OptionValue, Origin, PluginKind, PluginOption, PluginVersion, ReportDataset, ReportFile,
    ReportOutput, ReportPlugin, ReportRequirements,
};
pub use error::PluginStoreError;
pub use installed::{
    InstalledPlugin, InstalledPlugins, installed_plugin, installed_plugins, installed_report,
    plugin_directory_exists, remove_plugin,
};
pub use license::{
    FetchedLicense, LICENSE_LOGIN_POLL_PATH, LICENSE_LOGIN_START_PATH, LICENSE_PATH,
    LICENSES_DIRECTORY, LicenseClaims, LicenseFetchError, LicenseLoginStart, LicenseTerm,
    LicenseValidity, MAX_LICENSE_KEY_BYTES, MAX_LICENSE_RESPONSE_BYTES, StoredLicenseInfo,
    begin_license_login, fetch_license, fetch_plugin_license, list_stored_licenses,
    parse_license_claims, poll_license_login, required_license, store_license, stored_license,
};
pub use package::PluginPackage;
pub use report::{
    ExportedNetwork, ExportedReport, PolicyInForce, ReportExportError, ReportExportRequest,
    check_currency, check_options, check_policy, plugin_tax_year,
};
pub(crate) use signature::sha256_hex;
pub use signature::{CLAMS_PUBLISHER_KEY, PublisherKey, SIGNATURE_EXTENSION, Signer, admit};
pub use source::{PluginSource, RemotePlugin};
