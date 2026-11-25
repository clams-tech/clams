#![doc = r" Fetches a plugin's license from the license server its manifest names: one bounded POST with the user's key, no redirects, the server's own refusal message shown with the key removed."]

use std::time::{Duration, Instant};

use clams_http::{ApiRoot, Ceiling, Cleartext, Fetcher, Limits, Tls};
use clams_journal::plugin::PluginId;
use clams_plugin_host::{License, LicenseError, LicenseRequirement, redacted};
use clams_reports::tax_year::TaxYearError;
use serde::Deserialize;

use super::LicenseTerm;
use crate::connections::plugin::printable;
use crate::plugins::PluginStoreError;

#[doc = r" The path licenses are fetched from, under the license server's origin."]
pub const LICENSE_PATH: &str = "/v1/licenses";
#[doc = r" Most bytes of the key a license server issued the user."]
pub const MAX_LICENSE_KEY_BYTES: usize = 4 * 1024;
#[doc = r" Longest one license request may take."]
pub(super) const LICENSE_TIMEOUT: Duration = Duration::from_secs(60);
#[doc = r" Most bytes a license server's answer may hold."]
pub const MAX_LICENSE_RESPONSE_BYTES: usize = 16 * 1024;
#[doc = r" Most bytes of a server's refusal message that are shown."]
const MAX_REFUSAL_MESSAGE_BYTES: usize = 512;

#[doc = r" Why no license was fetched or stored. Messages never contain the key."]
#[derive(Debug, thiserror::Error)]
pub enum LicenseFetchError {
    #[doc = r" The plugin's manifest declares no `[license]`."]
    #[error(
        "plugin {plugin} needs no license: its manifest declares no [license] table, so there is nothing to fetch"
    )]
    Unlicensed {
        #[doc = r" The plugin."]
        plugin: PluginId,
    },
    #[doc = r" A tax-year license was asked for without a tax year."]
    #[error("plugin {plugin} sells one license per tax year; pass --tax-year YYYY")]
    TaxYearRequired {
        #[doc = r" The plugin."]
        plugin: PluginId,
    },
    #[doc = r" A period license was asked for with a tax year."]
    #[error(
        "plugin {plugin} sells a period license, which covers no tax year; run the fetch again without --tax-year {year}"
    )]
    TaxYearRefused {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The tax year given."]
        year: i32,
    },
    #[doc = r" The tax year is outside the supported years."]
    #[error(transparent)]
    TaxYear(#[from] TaxYearError),
    #[doc = r" The key is empty, too long or not printable text."]
    #[error(
        "the license key must be 1 to {MAX_LICENSE_KEY_BYTES} bytes of printable ASCII text; check the key file"
    )]
    InvalidKey,
    #[doc = r" The request could not be completed."]
    #[error("could not reach the license server at {url}; check your connection and try again")]
    Request {
        #[doc = r" The license URL."]
        url: String,
        #[doc = r" The transport failure."]
        #[source]
        source: clams_http::Error,
    },
    #[doc = r" The server refused, with its error code and message."]
    #[error(
        "the license server {server} refused a license for plugin {plugin} for {term} ({code}): {message}"
    )]
    Refused {
        #[doc = r" The license server."]
        server: String,
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The license asked for."]
        term: LicenseTerm,
        #[doc = r" The server's error code, such as `license_not_purchased`."]
        code: String,
        #[doc = r" The server's printable, bounded message."]
        message: String,
    },
    #[doc = r" The server answered success with a body that is not a license."]
    #[error("the license server {server} answered with a malformed license; try again later")]
    Malformed {
        #[doc = r" The license server."]
        server: String,
        #[doc = r" Why the answer is not a license."]
        #[source]
        source: serde_json::Error,
    },
    #[doc = r" The server answered with a license the host cannot store or pass to the plugin."]
    #[error(
        "the license server {server} answered with an unusable license ({source}); ask the plugin's publisher"
    )]
    Unusable {
        #[doc = r" The license server."]
        server: String,
        #[doc = r" What is wrong with it."]
        #[source]
        source: LicenseError,
    },
    #[doc = r" The server answered with something other than a license or a refusal."]
    #[error(
        "the license server {server} answered HTTP {status} without a license; try again later"
    )]
    Unexpected {
        #[doc = r" The license server."]
        server: String,
        #[doc = r" The HTTP status."]
        status: u16,
    },
    #[doc = r" Browser license login timed out before approval completed."]
    #[error(
        "timed out waiting for browser license login to complete; run plugin license login again"
    )]
    TimedOut,
    #[doc = r" Browser license login was cancelled by the user."]
    #[error("license login was cancelled before approval completed")]
    Cancelled,
    #[doc = r" The plugin is not installed, or the license could not be stored."]
    #[error(transparent)]
    Store(#[from] PluginStoreError),
}

#[derive(Deserialize)]
struct Issued {
    message: String,
    signature: String,
}

#[derive(Deserialize)]
pub(super) struct Refusal {
    pub(super) error: String,
    pub(super) message: String,
}

#[doc = r" `text` with the key removed, then reduced to printable ASCII and bounded, so no prefix of the"]
#[doc = r" key survives the bound."]
pub(super) fn shown(text: &str, key: &[u8]) -> String {
    redacted(text, &[key])
        .chars()
        .map(|character| {
            if character.is_ascii_graphic() || character == ' ' {
                character
            } else {
                '?'
            }
        })
        .take(MAX_REFUSAL_MESSAGE_BYTES)
        .collect()
}

struct Request<'request> {
    server: String,
    plugin: &'request PluginId,
    term: LicenseTerm,
    key: &'request [u8],
}

impl Request<'_> {
    fn answer(self, status: u16, body: &[u8]) -> Result<License, LicenseFetchError> {
        if status == 200 {
            let issued: Issued =
                serde_json::from_slice(body).map_err(|source| LicenseFetchError::Malformed {
                    server: self.server.clone(),
                    source,
                })?;
            return License::try_new(issued.message.into_bytes(), issued.signature.into_bytes())
                .map_err(|source| LicenseFetchError::Unusable {
                    server: self.server,
                    source,
                });
        }
        let refusal: Refusal =
            serde_json::from_slice(body).or(Err(LicenseFetchError::Unexpected {
                server: self.server.clone(),
                status,
            }))?;
        Err(LicenseFetchError::Refused {
            server: self.server,
            plugin: self.plugin.clone(),
            term: self.term,
            code: shown(&refusal.error, self.key),
            message: shown(&refusal.message, self.key),
        })
    }
}

#[doc = r" Asks the license server of `requirement` for `plugin`'s license for `term`, sending `key`,"]
#[doc = r" trimmed of surrounding whitespace, as a bearer token to that server alone. The request carries"]
#[doc = r" only the plugin id and the tax year. The license is returned as the server issued it,"]
#[doc = r" bounded but unverified."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`LicenseFetchError`] for an invalid key, a failed request, the server's refusal with"]
#[doc = r" its message, or an answer that is neither a usable license nor a refusal."]
pub fn fetch_license(
    requirement: &LicenseRequirement,
    key: &[u8],
    plugin: &PluginId,
    term: LicenseTerm,
) -> Result<License, LicenseFetchError> {
    let key = printable(key, MAX_LICENSE_KEY_BYTES).ok_or(LicenseFetchError::InvalidKey)?;
    let bearer = String::from_utf8(key).or(Err(LicenseFetchError::InvalidKey))?;
    let server = requirement.server().to_string();
    let url = format!("{server}{LICENSE_PATH}");
    let failed = |source| LicenseFetchError::Request {
        url: url.clone(),
        source,
    };
    let root = ApiRoot::parse(&server, Cleartext::LiteralLoopback).map_err(failed)?;
    let limits = Limits::new(
        LICENSE_TIMEOUT,
        MAX_LICENSE_RESPONSE_BYTES,
        Ceiling {
            max_timeout: None,
            max_response_bytes: MAX_LICENSE_RESPONSE_BYTES,
        },
    )
    .map_err(failed)?;
    let body = match term.tax_year() {
        Some(year) => format!("{{\"plugin\":\"{plugin}\",\"tax_year\":{year}}}"),
        None => format!("{{\"plugin\":\"{plugin}\"}}"),
    };
    let fetcher = Fetcher::new(root, limits, Tls::WebPki);
    let deadline = fetcher.deadline(None::<Instant>).map_err(failed)?;
    let reply = fetcher
        .execute(deadline, |client| {
            client
                .post(url.as_str())
                .bearer_auth(&bearer)
                .header("content-type", "application/json")
                .body(body)
        })
        .map_err(failed)?;
    Request {
        server,
        plugin,
        term,
        key: bearer.as_bytes(),
    }
    .answer(reply.status, &reply.body)
}
