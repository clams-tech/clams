#![doc = "NWC requests and transaction ids."]
use super::MAX_PAGE_RECORDS;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser::SerializeMap};
use std::{fmt, str::FromStr};

const MAX_TRANSACTION_ID_BYTES: usize = 256;

#[doc = r" Opaque wallet-service-scoped NWC-09 payment identity."]
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct TransactionId(String);

impl TransactionId {
    #[doc = r" Validates a nonempty bounded identifier without interpreting its format."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects identifiers longer than 256 bytes or containing control text."]
    pub fn new(value: impl Into<String>) -> Result<Self, RequestError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > MAX_TRANSACTION_ID_BYTES
            || value.chars().any(char::is_control)
        {
            return Err(RequestError::InvalidTransactionId);
        }
        Ok(Self(value))
    }

    #[doc = r" Exact opaque identifier supplied by the wallet service."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for TransactionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TransactionId([redacted])")
    }
}

#[doc = r" Checked NWC-05 current-view page request."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ListTransactionsRequest {
    from: u64,
    until: u64,
    limit: u8,
    offset: u64,
}

impl ListTransactionsRequest {
    #[doc = r" Constructs the supported list request profile."]
    #[doc = r""]
    #[doc = r" The wire request omits `unpaid` and the direction filter. NWC-05 defaults"]
    #[doc = r" `unpaid` to false for unpaid invoices. `from` and `until` are inclusive"]
    #[doc = r" Unix seconds bounding record creation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero `until`, `from` after `until`, or a record limit outside `1..=20`."]
    pub const fn new(from: u64, until: u64, limit: u8, offset: u64) -> Result<Self, RequestError> {
        if until == 0 || from > until {
            return Err(RequestError::InvalidUntil);
        }
        if limit == 0 || limit > MAX_PAGE_RECORDS {
            return Err(RequestError::InvalidLimit);
        }
        Ok(Self {
            from,
            until,
            limit,
            offset,
        })
    }

    #[doc = r" Inclusive start of the requested creation window, in Unix seconds."]
    #[must_use]
    pub const fn from(&self) -> u64 {
        self.from
    }

    #[doc = r" Inclusive end of the requested creation window, in Unix seconds."]
    #[must_use]
    pub const fn until(&self) -> u64 {
        self.until
    }

    #[doc = r" Maximum returned record count."]
    #[must_use]
    pub const fn limit(&self) -> u8 {
        self.limit
    }

    #[doc = r" Native positional page offset, never an identity or revision."]
    #[must_use]
    pub const fn offset(&self) -> u64 {
        self.offset
    }
}
impl fmt::Debug for ListTransactionsRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ListTransactionsRequest([redacted])")
    }
}

#[doc = r" Exact supported NWC-09 lookup selector."]
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum LookupSelector {
    #[doc = r" Stable wallet-service-scoped native record identity."]
    TransactionId(TransactionId),
    #[doc = r" Legacy BOLT11 correlation selector, not a native record identity."]
    Bolt11PaymentHash(super::PaymentHash),
}
impl fmt::Debug for LookupSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LookupSelector([redacted])")
    }
}

impl Serialize for LookupSelector {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "snake_case", tag = "kind", content = "value")]
        enum Wire<'a> {
            TransactionId(&'a str),
            Bolt11PaymentHash(String),
        }

        match self {
            Self::TransactionId(id) => Wire::TransactionId(id.as_str()),
            Self::Bolt11PaymentHash(hash) => Wire::Bolt11PaymentHash(hash.to_hex()),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for LookupSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(
            deny_unknown_fields,
            rename_all = "snake_case",
            tag = "kind",
            content = "value"
        )]
        enum Wire {
            TransactionId(String),
            Bolt11PaymentHash(String),
        }

        match Wire::deserialize(deserializer)? {
            Wire::TransactionId(value) => TransactionId::new(value)
                .map(Self::TransactionId)
                .map_err(de::Error::custom),
            Wire::Bolt11PaymentHash(value) => value
                .parse()
                .map(Self::Bolt11PaymentHash)
                .map_err(de::Error::custom),
        }
    }
}

#[doc = r" Closed plaintext request surface for the usable NWC profile."]
#[derive(Clone, PartialEq, Eq)]
pub enum Request {
    #[doc = r" Inspect connection methods and network assertions."]
    GetInfo,
    #[doc = r" Read the wallet service balance in millisatoshis."]
    GetBalance,
    #[doc = r" Discover bounded transaction candidates."]
    ListTransactions(ListTransactionsRequest),
    #[doc = r" Resolve exactly one authoritative current payment record."]
    LookupPayment(LookupSelector),
}

impl Request {
    #[doc = r" Fixed NWC method name used to bind a decrypted response."]
    #[must_use]
    pub const fn method(&self) -> &'static str {
        match self {
            Self::GetInfo => "get_info",
            Self::GetBalance => "get_balance",
            Self::ListTransactions(_) => "list_transactions",
            Self::LookupPayment(_) => "lookup_payment",
        }
    }
}

#[doc = r" Invalid request input with no supplied value in diagnostics."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    #[doc = r" The list window must end at a positive Unix second and not start after it."]
    #[error("NWC list request requires a positive until second and from not after until")]
    InvalidUntil,
    #[doc = r" Page size must be in the reviewed profile range."]
    #[error("NWC list request requires 1..=20 records")]
    InvalidLimit,
    #[doc = r" Opaque transaction identity is empty, too long, or contains controls."]
    #[error("invalid NWC transaction identifier")]
    InvalidTransactionId,
    #[doc = r" BOLT11 payment hash is not exactly 32 lowercase-hex bytes."]
    #[error("invalid NWC BOLT11 payment hash")]
    InvalidPaymentHash,
}

impl FromStr for super::PaymentHash {
    type Err = RequestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or(RequestError::InvalidPaymentHash)
    }
}

impl Serialize for Request {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("method", self.method())?;
        match self {
            Self::GetInfo | Self::GetBalance => map.serialize_entry("params", &EmptyParams {})?,
            Self::ListTransactions(request) => {
                map.serialize_entry("params", &ListParams::from(*request))?;
            }
            Self::LookupPayment(LookupSelector::TransactionId(id)) => {
                map.serialize_entry(
                    "params",
                    &TransactionIdParams {
                        transaction_id: id.as_str(),
                    },
                )?;
            }
            Self::LookupPayment(LookupSelector::Bolt11PaymentHash(hash)) => {
                map.serialize_entry(
                    "params",
                    &PaymentHashParams {
                        payment_hash: hash.to_hex(),
                    },
                )?;
            }
        }
        map.end()
    }
}

#[derive(Serialize)]
struct EmptyParams {}

#[derive(Serialize)]
struct ListParams {
    from: u64,
    until: u64,
    limit: u8,
    offset: u64,
}

impl From<ListTransactionsRequest> for ListParams {
    fn from(value: ListTransactionsRequest) -> Self {
        Self {
            from: value.from,
            until: value.until,
            limit: value.limit,
            offset: value.offset,
        }
    }
}

#[derive(Serialize)]
struct TransactionIdParams<'a> {
    transaction_id: &'a str,
}

#[derive(Serialize)]
struct PaymentHashParams {
    payment_hash: String,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(self.method()).finish_non_exhaustive()
    }
}
