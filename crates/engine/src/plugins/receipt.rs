#![doc = r" Fetches a Clams receipt for one report plugin and tax year from the Clams account server: one bounded POST with the account key, no redirects, the server's own refusal message surfaced."]

use std::time::{Duration, Instant};

use clams_http::{ApiRoot, Ceiling, Cleartext, Fetcher, Limits, Tls};
use clams_journal::plugin::PluginId;
use clams_plugin_host::{ReportReceipt, redacted};
use serde::Deserialize;

use crate::connections::plugin::{MAX_ACCOUNT_KEY_BYTES, printable};

#[doc = r" The account server path receipts are issued at, under the registry's origin."]
pub const RECEIPT_PATH: &str = "/v1/receipts";
#[doc = r" Longest one receipt request may take."]
const RECEIPT_TIMEOUT: Duration = Duration::from_secs(60);
#[doc = r" Most bytes a receipt response may hold."]
pub const MAX_RECEIPT_RESPONSE_BYTES: usize = 16 * 1024;
#[doc = r" Most bytes of a server's refusal message that are shown."]
const MAX_REFUSAL_MESSAGE_BYTES: usize = 512;

#[doc = r" Why no receipt was issued. Messages never contain the account key."]
#[derive(Debug, thiserror::Error)]
pub enum ReceiptError {
    #[doc = r" The account key is empty, too long or not printable text."]
    #[error(
        "the account key must be 1 to {MAX_ACCOUNT_KEY_BYTES} bytes of printable ASCII text; check the key file"
    )]
    InvalidAccountKey,
    #[doc = r" The registry URL has no usable origin."]
    #[error("the Clams plugin registry {0} is not an https URL, so it has no account server")]
    Registry(String),
    #[doc = r" The request could not be completed."]
    #[error(
        "could not reach the Clams account server at {url}; check your connection and try again"
    )]
    Request {
        #[doc = r" The receipt URL."]
        url: String,
        #[doc = r" The transport failure."]
        #[source]
        source: clams_http::Error,
    },
    #[doc = r" The server refused, with its error code and message."]
    #[error(
        "the Clams account server refused a receipt for plugin {plugin} tax year {year} ({code}): {message}"
    )]
    Refused {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The tax year."]
        year: i32,
        #[doc = r" The server's error code, such as `tax_year_not_purchased`."]
        code: String,
        #[doc = r" The server's printable, bounded message."]
        message: String,
    },
    #[doc = r" The server answered success with a body that is not a receipt."]
    #[error("the Clams account server answered with a malformed receipt; try again later")]
    Malformed(#[source] serde_json::Error),
    #[doc = r" The server answered with something other than a receipt or a refusal."]
    #[error("the Clams account server answered HTTP {status} without a receipt; try again later")]
    Unexpected {
        #[doc = r" The HTTP status."]
        status: u16,
    },
}

#[derive(Deserialize)]
struct Issued {
    receipt: String,
    message: String,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
    message: String,
}

#[doc = r" `text` with the account key removed, then reduced to printable ASCII and bounded, so no"]
#[doc = r" prefix of the key survives the bound."]
fn shown(text: &str, key: &[u8]) -> String {
    redacted(text, key)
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

#[doc = r" The receipt URL on the origin of `registry`, such as `https://account.clams.tech/v1/receipts`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`ReceiptError::Registry`] when `registry` is not an https or loopback http URL."]
pub fn receipt_url(registry: &str) -> Result<(ApiRoot, String), ReceiptError> {
    let rejected = || ReceiptError::Registry(registry.to_owned());
    let root = ApiRoot::parse(registry, Cleartext::LiteralLoopback).or(Err(rejected()))?;
    let url = root.join(RECEIPT_PATH).or(Err(rejected()))?;
    Ok((root, url.to_string()))
}

struct Request<'request> {
    plugin: &'request PluginId,
    year: i32,
    key: &'request [u8],
}

impl Request<'_> {
    fn answer(&self, status: u16, body: &[u8]) -> Result<ReportReceipt, ReceiptError> {
        if status == 200 {
            let issued: Issued = serde_json::from_slice(body).map_err(ReceiptError::Malformed)?;
            return Ok(ReportReceipt {
                message: issued.message.into_bytes(),
                signature: issued.receipt.into_bytes(),
            });
        }
        let refusal: Refusal =
            serde_json::from_slice(body).or(Err(ReceiptError::Unexpected { status }))?;
        Err(ReceiptError::Refused {
            plugin: self.plugin.clone(),
            year: self.year,
            code: shown(&refusal.error, self.key),
            message: shown(&refusal.message, self.key),
        })
    }
}

#[doc = r" Asks the account server of `registry` for the receipt of `plugin` and tax `year`, sending"]
#[doc = r" `account_key`, trimmed of surrounding whitespace, as a bearer token. The receipt is passed to"]
#[doc = r" the plugin as the server issued it; the host does not check it."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`ReceiptError`] for an invalid key or registry, a failed request, the server's"]
#[doc = r" refusal with its message, or an answer that is neither a receipt nor a refusal."]
pub fn fetch_receipt(
    registry: &str,
    account_key: &[u8],
    plugin: &PluginId,
    year: i32,
) -> Result<ReportReceipt, ReceiptError> {
    let key =
        printable(account_key, MAX_ACCOUNT_KEY_BYTES).ok_or(ReceiptError::InvalidAccountKey)?;
    let bearer = String::from_utf8(key).or(Err(ReceiptError::InvalidAccountKey))?;
    let (root, url) = receipt_url(registry)?;
    let failed = |source| ReceiptError::Request {
        url: url.clone(),
        source,
    };
    let limits = Limits::new(
        RECEIPT_TIMEOUT,
        MAX_RECEIPT_RESPONSE_BYTES,
        Ceiling {
            max_timeout: None,
            max_response_bytes: MAX_RECEIPT_RESPONSE_BYTES,
        },
    )
    .map_err(failed)?;
    let fetcher = Fetcher::new(root, limits, Tls::WebPki);
    let body = format!("{{\"plugin\":\"{plugin}\",\"tax_year\":{year}}}");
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
        plugin,
        year,
        key: bearer.as_bytes(),
    }
    .answer(reply.status, &reply.body)
}
