#![doc = "Cause: the preserved source error behind a decode or normalization failure."]
use serde_json::error::Category;
use std::num::{IntErrorKind, ParseIntError, TryFromIntError};
use std::str::Utf8Error;

#[doc = r" Classification of a rejected JSON payload."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsonErrorKind {
    #[doc = r" An I/O error occurred while reading JSON."]
    Io,
    #[doc = r" The input was not valid JSON syntax."]
    Syntax,
    #[doc = r" The JSON value was valid syntax, but invalid for the expected data shape."]
    Data,
    #[doc = r" The JSON input ended unexpectedly."]
    Eof,
}

impl JsonErrorKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::Syntax => "syntax",
            Self::Data => "data",
            Self::Eof => "unexpected end of input",
        }
    }
}

#[doc = r" Content-free reason a lower-level decoder rejected a value."]
#[doc = r""]
#[doc = r" A cause records the class of failure reported by the parsing or conversion"]
#[doc = r" that rejected the value, never the rejected text, so decode errors keep their"]
#[doc = r" contract of omitting payload and request contents."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Cause {
    #[doc = r" The value failed a domain rule; no lower-level parser reported it."]
    #[error("rejected by validation")]
    Rejected,
    #[doc = r" Bytes were not valid UTF-8."]
    #[error("not valid UTF-8")]
    Utf8,
    #[doc = r" Text was not valid hexadecimal."]
    #[error("not valid hexadecimal")]
    Hex,
    #[doc = r" Text was not a valid integer."]
    #[error("not a valid integer")]
    IntegerSyntax,
    #[doc = r" An integer did not fit the target type."]
    #[error("integer out of range")]
    IntegerRange,
    #[doc = r" JSON was rejected by the parser."]
    #[error("malformed JSON ({})", .0.as_str())]
    Json(JsonErrorKind),
    #[doc = r" Bitcoin consensus bytes were rejected."]
    #[error("malformed consensus encoding")]
    Consensus,
    #[doc = r" Protobuf bytes were rejected."]
    #[error("malformed protobuf encoding")]
    Protobuf,
    #[doc = r" An identifier, key or hash had an invalid encoding."]
    #[error("malformed identifier")]
    Identifier,
    #[doc = r" A delimited text record could not be read."]
    #[error("malformed delimited text")]
    Csv,
    #[doc = r" Text was not valid base64."]
    #[error("not valid base64")]
    Base64,
    #[doc = r" A byte string did not have the required fixed length."]
    #[error("unexpected byte length")]
    Length,
    #[doc = r" A domain constructor rejected its inputs."]
    #[error("rejected by constructor")]
    Construction,
    #[doc = r" A nested typed validator or decoder rejected the value."]
    #[error("rejected by a nested decoder")]
    Nested,
    #[doc = r" A URL failed to parse."]
    #[error("malformed URL")]
    Url,
    #[doc = r" A timestamp was outside the representable range."]
    #[error("timestamp out of range")]
    Timestamp,
    #[doc = r" A decimal amount was malformed, negative or out of range."]
    #[error("malformed amount")]
    Amount,
}

impl From<Utf8Error> for Cause {
    fn from(_: Utf8Error) -> Self {
        Self::Utf8
    }
}

impl From<TryFromIntError> for Cause {
    fn from(_: TryFromIntError) -> Self {
        Self::IntegerRange
    }
}

impl From<ParseIntError> for Cause {
    fn from(error: ParseIntError) -> Self {
        if matches!(
            error.kind(),
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow
        ) {
            Self::IntegerRange
        } else {
            Self::IntegerSyntax
        }
    }
}

impl From<serde_json::Error> for Cause {
    fn from(error: serde_json::Error) -> Self {
        let kind = match error.classify() {
            Category::Io => JsonErrorKind::Io,
            Category::Syntax => JsonErrorKind::Syntax,
            Category::Data => JsonErrorKind::Data,
            Category::Eof => JsonErrorKind::Eof,
        };
        Self::Json(kind)
    }
}

impl From<bitcoin::amount::ParseAmountError> for Cause {
    fn from(_: bitcoin::amount::ParseAmountError) -> Self {
        Self::Amount
    }
}

impl From<bitcoin::hex::HexToBytesError> for Cause {
    fn from(_: bitcoin::hex::HexToBytesError) -> Self {
        Self::Hex
    }
}

impl From<bitcoin::hex::HexToArrayError> for Cause {
    fn from(_: bitcoin::hex::HexToArrayError) -> Self {
        Self::Identifier
    }
}

impl From<bitcoin::consensus::encode::Error> for Cause {
    fn from(_: bitcoin::consensus::encode::Error) -> Self {
        Self::Consensus
    }
}

impl From<std::net::AddrParseError> for Cause {
    fn from(_: std::net::AddrParseError) -> Self {
        Self::Identifier
    }
}

impl From<url::ParseError> for Cause {
    fn from(_: url::ParseError) -> Self {
        Self::Url
    }
}

impl From<crate::TimestampError> for Cause {
    fn from(_: crate::TimestampError) -> Self {
        Self::Timestamp
    }
}

#[cfg(feature = "lnd-grpc")]
impl From<prost::DecodeError> for Cause {
    fn from(_: prost::DecodeError) -> Self {
        Self::Protobuf
    }
}

impl From<std::array::TryFromSliceError> for Cause {
    fn from(_: std::array::TryFromSliceError) -> Self {
        Self::Length
    }
}

impl From<csv::Error> for Cause {
    fn from(_: csv::Error) -> Self {
        Self::Csv
    }
}

impl From<base64::DecodeError> for Cause {
    fn from(_: base64::DecodeError) -> Self {
        Self::Base64
    }
}

impl From<Vec<u8>> for Cause {
    fn from(_: Vec<u8>) -> Self {
        Self::Length
    }
}

impl From<bitcoin::blockdata::transaction::ParseOutPointError> for Cause {
    fn from(_: bitcoin::blockdata::transaction::ParseOutPointError) -> Self {
        Self::Identifier
    }
}

impl From<bitcoin::key::ParsePublicKeyError> for Cause {
    fn from(_: bitcoin::key::ParsePublicKeyError) -> Self {
        Self::Identifier
    }
}

impl From<crate::IdentityError> for Cause {
    fn from(_: crate::IdentityError) -> Self {
        Self::Identifier
    }
}

#[cfg(feature = "liquid")]
impl From<elements::encode::Error> for Cause {
    fn from(_: elements::encode::Error) -> Self {
        Self::Consensus
    }
}

#[cfg(feature = "liquid")]
impl From<elements::hex::Error> for Cause {
    fn from(_: elements::hex::Error) -> Self {
        Self::Hex
    }
}

impl From<bitcoin::secp256k1::Error> for Cause {
    fn from(_: bitcoin::secp256k1::Error) -> Self {
        Self::Identifier
    }
}

impl From<crate::lnd_rest::ForwardRequestError> for Cause {
    fn from(_: crate::lnd_rest::ForwardRequestError) -> Self {
        Self::Construction
    }
}

impl From<crate::nwc::RequestError> for Cause {
    fn from(_: crate::nwc::RequestError) -> Self {
        Self::Construction
    }
}

impl From<crate::nwc::DecodeError> for Cause {
    fn from(_: crate::nwc::DecodeError) -> Self {
        Self::Nested
    }
}

impl From<clams_ledger::IdError> for Cause {
    fn from(_: clams_ledger::IdError) -> Self {
        Self::Identifier
    }
}
