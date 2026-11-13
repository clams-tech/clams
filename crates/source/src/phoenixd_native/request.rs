#![doc = "phoenixd native requests and profiles."]
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, de};

use super::MAX_PAGE_RECORDS;

#[doc = r" Exact supported Phoenixd native API serialization profile."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    #[doc = r" ACINQ Phoenixd v0.9.1 native JSON DTOs."]
    #[serde(rename = "phoenixd_v0_9_1")]
    PhoenixdV091,
}

impl Profile {
    #[doc = r" Stable source profile name for retained fetch metadata."]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PhoenixdV091 => "phoenixd-native-v0.9.1-598c80d-review-only-v1",
        }
    }
}

#[doc = r" Bounded native payment-list selector from a lower time bound."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PaymentPageRequest {
    from_millis: u64,
    limit: u16,
    offset: u64,
}

impl PaymentPageRequest {
    #[doc = r" Construct the exact selector sent to Phoenixd with `all=false`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects signed-incompatible times, zero or excessive page"]
    #[doc = r" sizes, and offsets Phoenixd's signed parameters cannot hold."]
    pub const fn new(from_millis: u64, limit: u16, offset: u64) -> Result<Self, RequestError> {
        if from_millis > i64::MAX.unsigned_abs()
            || limit == 0
            || limit > MAX_PAGE_RECORDS
            || offset > i64::MAX.unsigned_abs()
        {
            return Err(RequestError);
        }
        Ok(Self {
            from_millis,
            limit,
            offset,
        })
    }

    #[doc = r" Inclusive lower Unix-millisecond bound."]
    #[must_use]
    pub const fn from_millis(self) -> u64 {
        self.from_millis
    }

    #[doc = r" Maximum rows requested."]
    #[must_use]
    pub const fn limit(self) -> u16 {
        self.limit
    }

    #[doc = r" Native offset; Phoenixd does not promise stable outgoing ordering."]
    #[must_use]
    pub const fn offset(self) -> u64 {
        self.offset
    }
}

impl<'de> Deserialize<'de> for PaymentPageRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            from_millis: u64,
            limit: u16,
            offset: u64,
        }
        let value = Repr::deserialize(deserializer)?;
        Self::new(value.from_millis, value.limit, value.offset).map_err(de::Error::custom)
    }
}

impl fmt::Debug for PaymentPageRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PaymentPageRequest([redacted])")
    }
}

#[doc = r" Invalid native page selector with no input values in diagnostics."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("invalid Phoenixd native payment page selector")]
pub struct RequestError;

#[doc = r" Closed Phoenixd v0.9.1 GET-only payment selector."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    #[doc = r" `GET /payments/incoming` with `all=false`."]
    IncomingPayments(PaymentPageRequest),
    #[doc = r" `GET /payments/outgoing` with `all=false`."]
    OutgoingPayments(PaymentPageRequest),
}

impl Request {
    #[doc = r" Fixed native path, never arbitrary caller-supplied method text."]
    #[must_use]
    pub const fn path(self) -> &'static str {
        match self {
            Self::IncomingPayments(_) => "payments/incoming",
            Self::OutgoingPayments(_) => "payments/outgoing",
        }
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct(self.path()).finish_non_exhaustive()
    }
}
