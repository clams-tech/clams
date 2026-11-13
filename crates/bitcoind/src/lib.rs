#![doc = r" Bounded, read-only Bitcoin Core JSON-RPC fetch."]
#![doc = r""]
#![doc = r" Call this blocking API from a synchronous thread, never an async executor."]

use std::{fmt, path::Path, time::Instant};

use clams_http::{ApiRoot, Cleartext, Fetcher, Tls};
use clams_source::bitcoin_rpc::Request;
use reqwest::header::HeaderValue;

mod cookie;
mod error;
mod limits;

pub use clams_source::bitcoin_rpc::BitcoinRpcEndpoint as Endpoint;
pub use cookie::{CookieError, MAX_RPC_COOKIE_BYTES, RpcCookie};
pub use error::Error;
pub use limits::Limits;

#[doc = r" Exact JSON-RPC response evidence. Bodies are redacted in Debug."]
pub type Response = clams_http::Response<Request>;

#[doc = r" Exact reply to one JSON-RPC batch: the requests in id order and the raw array body."]
pub type BatchResponse = clams_http::Response<Vec<Request>>;

#[doc = r" Response-body bound for a batch that carries verbose blocks. Mainnet blocks at"]
#[doc = r" verbosity 3 reach tens of megabytes, so this exceeds the configured ordinary bound."]
pub const MAX_BLOCK_BATCH_RESPONSE_BYTES: usize = 128 * 1024 * 1024;

#[doc = r" Reusable blocking client with no redirects, environment proxies, or retries."]
pub struct Client {
    fetcher: Box<Fetcher>,
    authorization: HeaderValue,
}

impl fmt::Debug for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.fetcher, formatter)
    }
}

impl Client {
    #[doc = "Routes onion requests through an explicit proxy; clearnet requests connect directly."]
    #[doc = "# Errors"]
    #[doc = "Returns a client-setup error if the HTTP library rejects the validated proxy address."]
    pub fn with_proxy(
        mut self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<Self, Error> {
        let proxy = proxy
            .map(clams_source::proxy::TorProxy::url)
            .transpose()
            .map_err(clams_http::Error::Url)?;
        self.fetcher = Box::new(self.fetcher.with_proxy(proxy)?);
        Ok(self)
    }

    #[doc = r" Initialize transport for one endpoint and a runtime cookie file."]
    #[doc = r""]
    #[doc = r" Cookie contents are read immediately and never retained in diagnostics."]
    #[doc = r" HTTP setup and endpoint DNS are deferred until the first fetch."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns cookie-file and endpoint failures. HTTP client setup is deferred until fetch."]
    pub fn new(endpoint: &Endpoint, limits: Limits, cookie_path: &Path) -> Result<Self, Error> {
        let cookie = RpcCookie::read(cookie_path)?;
        Self::from_cookie(endpoint, limits, cookie)
    }

    #[doc = r" Build a client from an already captured cookie without filesystem or"]
    #[doc = r" network access. DNS and HTTP setup remain deferred until the first fetch."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`Error::InvalidEndpoint`] when the endpoint violates the transport policy."]
    pub fn from_cookie(
        endpoint: &Endpoint,
        limits: Limits,
        cookie: RpcCookie,
    ) -> Result<Self, Error> {
        let root = ApiRoot::parse(endpoint.as_str(), Cleartext::LoopbackOrOnion)?;
        Ok(Self {
            fetcher: Box::new(Fetcher::new(root, limits.0, Tls::WebPki)),
            authorization: cookie.into_authorization(),
        })
    }

    #[doc = r" Fetch one read-only JSON-RPC method without interpreting its payload."]
    #[doc = r""]
    #[doc = r" Non-2xx responses are returned for archival, not converted into errors."]
    #[doc = r""]
    #[doc = r" Full blocks and raw transactions use a larger transport bound"]
    #[doc = r" (`MAX_TRANSIENT_RESPONSE_BYTES`) because mainnet blocks since ~2013"]
    #[doc = r" exceed the standard `max_response_bytes`. These responses are transient"]
    #[doc = r" (decoded and discarded, never retained as evidence)."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a redacted DNS, busy, setup, transport, timeout, or size failure."]
    pub fn fetch(&self, request: &Request) -> Result<Response, Error> {
        self.fetch_with_deadline(request, None)
    }

    #[doc = r" Fetch before both the configured timeout and `deadline`."]
    #[doc = r""]
    #[doc = r" Full blocks and raw transactions retain the transient transport bound,"]
    #[doc = r" just as in [`Self::fetch`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same redacted failures as [`Self::fetch`]."]
    pub fn fetch_until(&self, request: &Request, deadline: Instant) -> Result<Response, Error> {
        self.fetch_with_deadline(request, Some(deadline))
    }

    fn fetch_with_deadline(
        &self,
        request: &Request,
        requested: Option<Instant>,
    ) -> Result<Response, Error> {
        let limit = match request {
            Request::GetBlock { .. }
            | Request::GetRawTransaction { .. }
            | Request::GetTransactionDetail { .. } => {
                clams_source::bitcoin_rpc::MAX_TRANSIENT_RESPONSE_BYTES
            }
            Request::GetBlockVerbose { .. } => MAX_BLOCK_BATCH_RESPONSE_BYTES,
            Request::GetBlockHash { .. }
            | Request::GetBlockchainInfo
            | Request::GetBlockFilterIndexInfo
            | Request::GetBlockHeader { .. }
            | Request::GetBlockHeaderInfo { .. }
            | Request::ScanBlocks { .. } => self.fetcher.limits().max_response_bytes(),
        };
        self.fetch_with_limit(request, limit, requested)
    }

    #[doc = r" Fetch several requests as one JSON-RPC batch before the configured timeout and"]
    #[doc = r" `deadline`, when given."]
    #[doc = r""]
    #[doc = r" Request `i` carries id `i`. A batch holding a verbose block may be as large as"]
    #[doc = r" [`MAX_BLOCK_BATCH_RESPONSE_BYTES`]; any other batch obeys the configured bound. The body"]
    #[doc = r" is the raw reply array, left for the caller to split and decode."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same redacted failures as [`Self::fetch`]."]
    pub fn fetch_batch(
        &self,
        requests: &[Request],
        deadline: Option<Instant>,
    ) -> Result<BatchResponse, Error> {
        let limit = if requests
            .iter()
            .any(|request| matches!(request, Request::GetBlockVerbose { .. }))
        {
            MAX_BLOCK_BATCH_RESPONSE_BYTES
        } else {
            self.fetcher.limits().max_response_bytes()
        };
        let payload = serde_json::Value::Array(
            requests
                .iter()
                .zip(0_u64..)
                .map(|(request, id)| envelope(request, id))
                .collect(),
        );
        let reply = self.post(&payload, limit, deadline)?;
        Ok(BatchResponse::new(requests.to_vec(), reply))
    }

    fn fetch_with_limit(
        &self,
        request: &Request,
        limit: usize,
        requested: Option<Instant>,
    ) -> Result<Response, Error> {
        let reply = self.post(&envelope(request, 1), limit, requested)?;
        Ok(Response::new(request.clone(), reply))
    }

    fn post(
        &self,
        payload: &serde_json::Value,
        limit: usize,
        requested: Option<Instant>,
    ) -> Result<clams_http::Reply, Error> {
        let deadline = self.fetcher.deadline(requested)?;
        clams_http::ensure_unexpired(deadline)?;
        let url = self.fetcher.root().join("")?;
        Ok(self.fetcher.execute_with_limit(deadline, limit, |http| {
            http.post(url)
                .header(reqwest::header::AUTHORIZATION, self.authorization.clone())
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(payload.to_string())
        })?)
    }
}

fn envelope(request: &Request, id: u64) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "1.0",
        "id": id,
        "method": request.method(),
        "params": request.params(),
    })
}

