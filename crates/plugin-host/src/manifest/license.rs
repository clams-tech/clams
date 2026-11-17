#![doc = r" The `[license]` table of a manifest: the license server the host fetches the plugin's license from and whether a license covers one tax year or a period."]

use std::fmt;

use clams_http::{ApiRoot, Cleartext};
use serde::Deserialize;
use url::Url;

use super::ManifestError;
use super::world::PluginKind;

#[doc = r" The `[license]` table as written."]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawLicense {
    server: String,
    scope: String,
}

#[doc = r" What one license covers."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LicenseScope {
    #[doc = r" One tax year; the host fetches and stores one license per year."]
    TaxYear,
    #[doc = r" The period in force when it is fetched; a later fetch replaces it."]
    Period,
}

impl LicenseScope {
    #[doc = r" The scope as a manifest writes it: `tax-year` or `period`."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TaxYear => "tax-year",
            Self::Period => "period",
        }
    }
}

impl fmt::Display for LicenseScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[doc = r" A license server: a bare `https://host[:port]` origin, or `http://` to a literal loopback"]
#[doc = r" address, which never leaves the machine."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseServer(Url);

impl fmt::Display for LicenseServer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.origin().ascii_serialization())
    }
}

impl LicenseServer {
    fn parse(value: &str) -> Result<Self, ManifestError> {
        let rejected = || ManifestError::LicenseServer(value.to_owned());
        let url = Url::parse(value).or(Err(rejected()))?;
        let admitted = ApiRoot::parse(value, Cleartext::LiteralLoopback).is_ok();
        if admitted && super::origin::bare(&url) {
            Ok(Self(url))
        } else {
            Err(rejected())
        }
    }
}

#[doc = r" The license a plugin needs before the host calls it: where it is fetched and what it covers."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseRequirement {
    server: LicenseServer,
    scope: LicenseScope,
}

impl LicenseRequirement {
    #[doc = r" Validates the `[license]` table of a manifest of `kind`. A connector has no tax year, so its"]
    #[doc = r" scope must be `period`."]
    pub(super) fn parse(table: RawLicense, kind: PluginKind) -> Result<Self, ManifestError> {
        let scope = match table.scope.as_str() {
            "tax-year" => LicenseScope::TaxYear,
            "period" => LicenseScope::Period,
            _ => return Err(ManifestError::LicenseScope(table.scope)),
        };
        if kind == PluginKind::Connector && scope == LicenseScope::TaxYear {
            return Err(ManifestError::ConnectorLicenseScope);
        }
        Ok(Self {
            server: LicenseServer::parse(&table.server)?,
            scope,
        })
    }

    #[doc = r" The server the host fetches the plugin's license from."]
    #[must_use]
    pub const fn server(&self) -> &LicenseServer {
        &self.server
    }

    #[doc = r" What one license covers."]
    #[must_use]
    pub const fn scope(&self) -> LicenseScope {
        self.scope
    }
}
