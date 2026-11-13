#![doc = r" Upstream HTTP fetcher shared by the price sources."]
pub(crate) mod bitstamp;
pub(crate) mod coincodex;
pub(crate) mod fred;

use std::time::Duration;

use clams_rates::ModelError;

use crate::series::SeriesError;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT: &str = "clams-ratesd";

#[doc = "Why data could not be obtained from an upstream source. No variant carries a URL, so the"]
#[doc = "FRED API key cannot reach an error message."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum UpstreamError {
    #[doc = "The HTTP client could not be built."]
    #[error("HTTP client setup failed")]
    Setup(#[source] reqwest::Error),
    #[doc = "The request failed in transit."]
    #[error("upstream request failed")]
    Request(#[source] reqwest::Error),
    #[doc = "The upstream answered with a non-success status."]
    #[error("upstream returned HTTP status {0}")]
    Status(u16),
    #[doc = "The response exceeded its byte bound."]
    #[error("upstream response is too large")]
    TooLarge,
    #[doc = "The response was not the expected JSON."]
    #[error("upstream response is not valid JSON")]
    Json(#[source] serde_json::Error),
    #[doc = "The response described a different market than requested."]
    #[error("upstream response is for a different market")]
    WrongMarket,
    #[doc = "A candle or observation fell outside the requested window."]
    #[error("upstream data is outside the requested window")]
    OutOfWindow,
    #[doc = "A date was malformed."]
    #[error("upstream date is malformed")]
    Date(#[source] chrono::ParseError),
    #[doc = "A timestamp or price was invalid."]
    #[error(transparent)]
    Model(#[from] ModelError),
    #[doc = "Rows violated a series invariant."]
    #[error(transparent)]
    Series(#[from] SeriesError),
    #[doc = "The embedded prehistory dataset is malformed."]
    #[error("embedded dataset line {0} is malformed")]
    Dataset(usize),
}

#[doc = "A bounded HTTPS GET client for upstream APIs."]
#[derive(Clone, Debug)]
pub(crate) struct Fetcher {
    client: reqwest::Client,
    max_bytes: usize,
}

impl Fetcher {
    #[doc = "A client with a total timeout, no redirects, and responses capped at `max_bytes`."]
    pub(crate) fn new(max_bytes: usize) -> Result<Self, UpstreamError> {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .map_err(UpstreamError::Setup)?;
        Ok(Self { client, max_bytes })
    }

    #[doc = "GET `url` with query parameters and return the body, rejecting oversized ones."]
    pub(crate) async fn get(
        &self,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<u8>, UpstreamError> {
        let mut response = self
            .client
            .get(url)
            .query(query)
            .send()
            .await
            .map_err(redact)?;
        if !response.status().is_success() {
            return Err(UpstreamError::Status(response.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(redact)? {
            if body.len().saturating_add(chunk.len()) > self.max_bytes {
                return Err(UpstreamError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

fn redact(error: reqwest::Error) -> UpstreamError {
    UpstreamError::Request(error.without_url())
}
