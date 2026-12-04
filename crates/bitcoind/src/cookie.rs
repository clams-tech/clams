#![doc = r" bitcoind RPC cookie reading, bounds and authorization header."]
use std::{fmt, fs::File, io, io::Read, path::Path, str::Utf8Error};

use base64::Engine as _;
use reqwest::header::{HeaderValue, InvalidHeaderValue};

use super::Error;

#[doc = " Maximum raw Bitcoin Core cookie-file length accepted before trimming or encoding."]
pub const MAX_RPC_COOKIE_BYTES: usize = 1024;

#[doc = " Bytes read from a cookie file: the accepted maximum plus one byte to detect oversize input."]
const COOKIE_PREFIX_LIMIT: u64 = 1025;

#[doc = r" Why a Bitcoin Core cookie was rejected. Sources never include cookie contents."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum CookieError {
    #[doc = r" The input was empty or longer than [`MAX_RPC_COOKIE_BYTES`]."]
    #[error("Bitcoin Core RPC cookie is empty or exceeds its byte limit")]
    Size,
    #[doc = r" The cookie file could not be opened or read."]
    #[error("Bitcoin Core RPC cookie file could not be read")]
    Unreadable(#[source] io::Error),
    #[doc = r" The cookie is not valid UTF-8."]
    #[error("Bitcoin Core RPC cookie is not UTF-8")]
    NotUtf8(#[source] Utf8Error),
    #[doc = r" The trimmed cookie is empty or lacks the `user:pass` separator."]
    #[error("Bitcoin Core RPC cookie is not user:pass")]
    Malformed,
    #[doc = r" The encoded authorization is not a valid HTTP header value."]
    #[error("Bitcoin Core RPC cookie is not a valid header value")]
    InvalidHeader(#[source] InvalidHeaderValue),
}

impl From<CookieError> for Error {
    fn from(error: CookieError) -> Self {
        match error {
            CookieError::Size
            | CookieError::Unreadable(_)
            | CookieError::NotUtf8(_)
            | CookieError::Malformed
            | CookieError::InvalidHeader(_) => Self::InvalidCookie,
        }
    }
}

fn read_cookie_prefix<R: Read>(reader: R) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(COOKIE_PREFIX_LIMIT).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[doc = r"A validated Bitcoin Core cookie captured as its HTTP authorization value."]
#[doc = r""]
#[doc = r"The original cookie bytes are discarded after parsing. Debug output never"]
#[doc = r"includes the credential."]
pub struct RpcCookie {
    authorization: HeaderValue,
}

impl RpcCookie {
    #[doc = r"Parse raw cookie bytes without retaining their original contents."]
    #[doc = r""]
    #[doc = r"The 1,024-byte limit applies before UTF-8 decoding and whitespace trim."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r"Returns [`CookieError`] for empty, oversized, malformed, or"]
    #[doc = r"invalid-header input."]
    pub fn parse(bytes: &[u8]) -> Result<Self, CookieError> {
        if bytes.is_empty() || bytes.len() > MAX_RPC_COOKIE_BYTES {
            return Err(CookieError::Size);
        }
        let cookie = std::str::from_utf8(bytes)
            .map_err(CookieError::NotUtf8)?
            .trim();
        if cookie.is_empty() || !cookie.contains(':') {
            return Err(CookieError::Malformed);
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(cookie.as_bytes());
        let mut authorization = HeaderValue::from_str(&format!("Basic {encoded}"))
            .map_err(CookieError::InvalidHeader)?;
        authorization.set_sensitive(true);
        Ok(Self { authorization })
    }

    #[doc = r"Read and validate a cookie file using at most one byte beyond the limit."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r"Returns [`CookieError`] for file-open, file-read, and validation"]
    #[doc = r"failures, keeping the underlying cause."]
    pub fn read_checked(path: &Path) -> Result<Self, CookieError> {
        let file = File::open(path).map_err(CookieError::Unreadable)?;
        let bytes = read_cookie_prefix(file).map_err(CookieError::Unreadable)?;
        Self::parse(&bytes)
    }

    #[doc = r"Read and validate a cookie file, reporting only the safe failure category."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r"Returns [`Error::InvalidCookie`] for every [`CookieError`]."]
    pub fn read(path: &Path) -> Result<Self, Error> {
        Ok(Self::read_checked(path)?)
    }

    pub(super) fn into_authorization(self) -> HeaderValue {
        self.authorization
    }
}

impl fmt::Debug for RpcCookie {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RpcCookie([redacted])")
    }
}

