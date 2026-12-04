#![doc = r" Bounded HTTP response types and cancellable chunked body reading."]

use std::{fmt, io::Read, time::Instant};

use reqwest::blocking;

use crate::{Error, ensure_unexpired};

#[doc = r" Chunk size used for bounded, cancellable response-body reads."]
const CHUNK_BYTES: usize = 8192;

#[doc = r" Cancellation predicate polled before requests and between response-body chunks."]
pub type CancelCheck<'a> = &'a dyn Fn() -> bool;

#[doc = r" Exact bounded HTTP response evidence."]
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub struct Reply {
    #[doc = r" HTTP status, including non-success statuses."]
    pub status: u16,
    #[doc = r" Response headers as received."]
    pub headers: reqwest::header::HeaderMap,
    #[doc = r" Exact bounded response body."]
    pub body: Vec<u8>,
}

impl Reply {
    #[doc = r" Construct a bounded HTTP reply."]
    #[must_use]
    pub const fn new(status: u16, headers: reqwest::header::HeaderMap, body: Vec<u8>) -> Self {
        Self {
            status,
            headers,
            body,
        }
    }
}

#[doc = r" Exact HTTP response evidence tied to the closed request that produced it."]
#[doc = r""]
#[doc = r" Debug output omits the request and the body."]
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub struct Response<R> {
    #[doc = r" Closed request that produced this response."]
    pub request: R,
    #[doc = r" HTTP status, including non-success statuses."]
    pub status: u16,
    #[doc = r" Exact bounded response body, including malformed protocol payloads."]
    pub body: Vec<u8>,
}

impl<R> Response<R> {
    #[doc = r" Attach the closed request to a bounded reply."]
    #[must_use]
    pub fn new(request: R, reply: Reply) -> Self {
        Self {
            request,
            status: reply.status,
            body: reply.body,
        }
    }
}

impl<R> fmt::Debug for Response<R> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Response")
            .field("status", &self.status)
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

#[doc = r" Whether a fetcher hands back response bodies as received or decoded from gzip or deflate."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BodyEncoding {
    #[doc = r" Bodies are returned byte for byte as received; nothing is decompressed."]
    #[default]
    Exact,
    #[doc = r" The client advertises `Accept-Encoding: gzip, deflate` and returns the decoded body,"]
    #[doc = r" bounded by the response-size limit after decoding, without `Content-Encoding` or"]
    #[doc = r" `Content-Length` headers."]
    Decoded,
}

pub(crate) fn ensure_not_cancelled(is_cancelled: CancelCheck<'_>) -> Result<(), Error> {
    if is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) fn retain_cancellable(
    response: blocking::Response,
    deadline: Instant,
    max_bytes: usize,
    is_cancelled: CancelCheck<'_>,
) -> Result<Reply, Error> {
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let bound = u64::try_from(max_bytes).map_err(Error::BoundConversion)?;
    if response
        .content_length()
        .is_some_and(|length| length > bound)
    {
        return Err(Error::ResponseTooLarge);
    }
    let mut limited = response.take(bound.saturating_add(1));
    let body = read_chunks(&mut limited, deadline, max_bytes, is_cancelled)?;
    Ok(Reply {
        status,
        headers,
        body,
    })
}

pub(crate) fn read_chunks(
    reader: &mut impl Read,
    deadline: Instant,
    max_bytes: usize,
    is_cancelled: CancelCheck<'_>,
) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    let mut chunk = [0_u8; CHUNK_BYTES];
    loop {
        ensure_not_cancelled(is_cancelled)?;
        ensure_unexpired(deadline)?;
        let read = match reader.read(&mut chunk) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                ensure_not_cancelled(is_cancelled)?;
                return Err(Error::from_body(error, deadline));
            }
        };
        if read == 0 {
            return Ok(body);
        }
        body.extend(chunk.iter().take(read));
        if body.len() > max_bytes {
            return Err(Error::ResponseTooLarge);
        }
    }
}
