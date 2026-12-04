#![doc = r" Browser-based license login: starts a login session with the manifest's license server, opens its page on that same origin, polls until issued or denied, and stores the license."]

use std::path::Path;
use std::time::{Duration, Instant};

use clams_http::{ApiRoot, Ceiling, Cleartext, Fetcher, Limits};
use clams_journal::plugin::PluginId;
use clams_plugin_host::{License, LicenseRequirement, LicenseScope};
use serde::Deserialize;

use super::fetch::{LICENSE_TIMEOUT, MAX_LICENSE_RESPONSE_BYTES, Refusal, shown};
use super::{FetchedLicense, LicenseFetchError, LicenseTerm, store_license};
use crate::CancellationToken;
use crate::plugins::{PluginStoreError, installed_plugin};

#[doc = r" Path that starts a browser license login session on the license server."]
pub const LICENSE_LOGIN_START_PATH: &str = "/v1/license-logins";
#[doc = r" Path that polls a browser license login session on the license server."]
pub const LICENSE_LOGIN_POLL_PATH: &str = "/v1/license-logins/poll";
const MIN_POLL_INTERVAL: Duration = Duration::from_secs(1);
const MAX_POLL_INTERVAL: Duration = Duration::from_secs(10);
const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(2);
const SLEEP_STEP: Duration = Duration::from_millis(100);
const MAX_URL_BYTES: usize = 2048;
const MAX_POLL_TOKEN_BYTES: usize = 1024;

#[doc = r" An in-progress browser license login session returned by the manifest's license server."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct LicenseLoginStart {
    #[doc = r" The manifest's approved license server origin."]
    pub server: String,
    #[doc = r" The plugin being licensed."]
    pub plugin: PluginId,
    #[doc = r" The requested scope."]
    pub scope: LicenseScope,
    #[doc = r" The requested term."]
    pub term: LicenseTerm,
    #[doc = r" Browser page URL on the license server's origin for the user to approve."]
    pub authorization_url: String,
    poll_token: String,
    poll_interval: Duration,
}

#[derive(Deserialize)]
struct StartedLogin {
    authorization_url: String,
    poll_token: String,
    poll_interval_seconds: Option<u64>,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum PollAnswer {
    Pending,
    Issued { message: String, signature: String },
    Denied { message: String },
}

fn fetcher(server: &str, url: &str) -> Result<Fetcher, LicenseFetchError> {
    let failed = |source| LicenseFetchError::Request {
        url: url.to_owned(),
        source,
    };
    let root = ApiRoot::parse(server, Cleartext::LiteralLoopback).map_err(failed)?;
    let limits = Limits::new(
        LICENSE_TIMEOUT,
        MAX_LICENSE_RESPONSE_BYTES,
        Ceiling {
            max_timeout: None,
            max_response_bytes: MAX_LICENSE_RESPONSE_BYTES,
        },
    )
    .map_err(failed)?;
    Ok(crate::plugins::fetcher(server, root, limits))
}

fn validate_login_url(server: &str, url: &str) -> bool {
    if url.is_empty() || url.len() > MAX_URL_BYTES {
        return false;
    }
    let prefix = format!("{server}/");
    url.starts_with(&prefix) && url.bytes().all(|byte| byte.is_ascii_graphic())
}

fn requirement_and_term(
    directory: &Path,
    plugin: &PluginId,
    tax_year: Option<i32>,
) -> Result<(LicenseRequirement, LicenseTerm), LicenseFetchError> {
    let installed =
        installed_plugin(directory, plugin)?.ok_or_else(|| PluginStoreError::NotInstalled {
            plugin: plugin.clone(),
        })?;
    let requirement =
        installed
            .manifest()
            .license()
            .cloned()
            .ok_or_else(|| LicenseFetchError::Unlicensed {
                plugin: plugin.clone(),
            })?;
    let term = LicenseTerm::requested(plugin, requirement.scope(), tax_year)?;
    Ok((requirement, term))
}

#[doc = r" Starts a browser-based license login session on the installed plugin's manifest license server."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`LicenseFetchError`] when the plugin is missing or unlicensed, `--tax-year` mismatches"]
#[doc = r" scope, the server is unreachable or refuses, or its response is malformed or off-origin."]
pub fn begin_license_login(
    directory: &Path,
    plugin: &PluginId,
    tax_year: Option<i32>,
) -> Result<LicenseLoginStart, LicenseFetchError> {
    let (requirement, term) = requirement_and_term(directory, plugin, tax_year)?;
    let server = requirement.server().to_string();
    let url = format!("{server}{LICENSE_LOGIN_START_PATH}");
    let client = fetcher(&server, &url)?;
    let deadline =
        client
            .deadline(None::<Instant>)
            .map_err(|source| LicenseFetchError::Request {
                url: url.clone(),
                source,
            })?;
    let body = match term.tax_year() {
        Some(year) => format!("{{\"plugin\":\"{plugin}\",\"tax_year\":{year}}}"),
        None => format!("{{\"plugin\":\"{plugin}\"}}"),
    };
    let reply = client
        .execute(deadline, |http| {
            http.post(url.as_str())
                .header("content-type", "application/json")
                .body(body)
        })
        .map_err(|source| LicenseFetchError::Request {
            url: url.clone(),
            source,
        })?;
    if reply.status != 200 {
        return Err(refusal_error(
            &server,
            plugin,
            term,
            reply.status,
            &reply.body,
            &[],
        ));
    }
    let started: StartedLogin =
        serde_json::from_slice(&reply.body).map_err(|source| LicenseFetchError::Malformed {
            server: server.clone(),
            source,
        })?;
    if !validate_login_url(&server, &started.authorization_url)
        || started.poll_token.is_empty()
        || started.poll_token.len() > MAX_POLL_TOKEN_BYTES
    {
        return Err(LicenseFetchError::Unexpected {
            server,
            status: reply.status,
        });
    }
    let interval = started
        .poll_interval_seconds
        .map_or(DEFAULT_POLL_INTERVAL, |secs| {
            Duration::from_secs(secs).clamp(MIN_POLL_INTERVAL, MAX_POLL_INTERVAL)
        });
    Ok(LicenseLoginStart {
        server,
        plugin: plugin.clone(),
        scope: requirement.scope(),
        term,
        authorization_url: started.authorization_url,
        poll_token: started.poll_token,
        poll_interval: interval,
    })
}

fn refusal_error(
    server: &str,
    plugin: &PluginId,
    term: LicenseTerm,
    status: u16,
    body: &[u8],
    secret: &[u8],
) -> LicenseFetchError {
    let Ok(refusal) = serde_json::from_slice::<Refusal>(body) else {
        return LicenseFetchError::Unexpected {
            server: server.to_owned(),
            status,
        };
    };
    LicenseFetchError::Refused {
        server: server.to_owned(),
        plugin: plugin.clone(),
        term,
        code: shown(&refusal.error, secret),
        message: shown(&refusal.message, secret),
    }
}

fn wait_interval(
    interval: Duration,
    deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<(), LicenseFetchError> {
    let target = Instant::now().checked_add(interval).unwrap_or(deadline);
    let until = target.min(deadline);
    while Instant::now() < until {
        if cancellation.is_cancelled() {
            return Err(LicenseFetchError::Cancelled);
        }
        let remaining = until.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(SLEEP_STEP));
    }
    Ok(())
}

#[doc = r" Polls an in-progress license login session until the server issues or denies a license, or"]
#[doc = r" `deadline` / `cancellation` stops waiting, then stores the license beside the plugin."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`LicenseFetchError`] on timeout, cancellation, denial, transport error or write failure."]
pub fn poll_license_login(
    directory: &Path,
    start: &LicenseLoginStart,
    deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<FetchedLicense, LicenseFetchError> {
    let url = format!("{}{LICENSE_LOGIN_POLL_PATH}", start.server);
    let client = fetcher(&start.server, &url)?;
    let token_bytes = start.poll_token.as_bytes();
    let payload = serde_json::json!({ "poll_token": start.poll_token }).to_string();
    loop {
        if cancellation.is_cancelled() {
            return Err(LicenseFetchError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(LicenseFetchError::TimedOut);
        }
        let call_deadline =
            client
                .deadline(Some(deadline))
                .map_err(|source| LicenseFetchError::Request {
                    url: url.clone(),
                    source,
                })?;
        let reply = client
            .execute(call_deadline, |http| {
                http.post(url.as_str())
                    .header("content-type", "application/json")
                    .body(payload.clone())
            })
            .map_err(|source| LicenseFetchError::Request {
                url: url.clone(),
                source,
            })?;
        if reply.status != 200 {
            return Err(refusal_error(
                &start.server,
                &start.plugin,
                start.term,
                reply.status,
                &reply.body,
                token_bytes,
            ));
        }
        let answer: PollAnswer =
            serde_json::from_slice(&reply.body).map_err(|source| LicenseFetchError::Malformed {
                server: start.server.clone(),
                source,
            })?;
        match answer {
            PollAnswer::Pending => wait_interval(start.poll_interval, deadline, cancellation)?,
            PollAnswer::Denied { message } => {
                return Err(LicenseFetchError::Refused {
                    server: start.server.clone(),
                    plugin: start.plugin.clone(),
                    term: start.term,
                    code: "login_denied".to_owned(),
                    message: shown(&message, token_bytes),
                });
            }
            PollAnswer::Issued { message, signature } => {
                let license = License::try_new(message.into_bytes(), signature.into_bytes())
                    .map_err(|source| LicenseFetchError::Unusable {
                        server: start.server.clone(),
                        source,
                    })?;
                let replaced = store_license(directory, &start.plugin, start.term, &license)?;
                return Ok(FetchedLicense {
                    server: start.server.clone(),
                    scope: start.scope,
                    term: start.term,
                    replaced,
                });
            }
        }
    }
}
