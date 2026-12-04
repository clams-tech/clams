#![doc = r" phoenixd payment page request parameters."]
use std::fmt;

use crate::{Error, MAX_PAYMENT_PAGE_SIZE};

#[doc = r" Explicit bounded default-filtered payment page."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PaymentPage {
    from_millis: u64,
    limit: u16,
    offset: u64,
}

impl PaymentPage {
    #[doc = r" Select Phoenixd payments from a lower time bound and one bounded page."]
    #[doc = r""]
    #[doc = r" The generated query always uses `all=false`: Phoenixd returns received"]
    #[doc = r" incoming payments and successful outgoing payments. Pending outgoing"]
    #[doc = r" payments are excluded by Phoenixd's `listSuccessful` query."]
    #[doc = r" Phoenixd's own `limit` and `offset` page the result; the upper bound defaults to now."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero or excessive page sizes, and values that"]
    #[doc = r" cannot be represented by Phoenixd's signed Kotlin `Long` parameters."]
    pub const fn new(from_millis: u64, limit: u16, offset: u64) -> Result<Self, Error> {
        if from_millis > i64::MAX.cast_unsigned()
            || limit == 0
            || limit > MAX_PAYMENT_PAGE_SIZE
            || offset > i64::MAX.cast_unsigned()
        {
            return Err(Error::InvalidRequest);
        }
        Ok(Self {
            from_millis,
            limit,
            offset,
        })
    }

    #[doc = r" Inclusive lower bound in Unix epoch milliseconds."]
    #[must_use]
    pub const fn from_millis(self) -> u64 {
        self.from_millis
    }

    #[doc = r" Maximum number of native rows requested."]
    #[must_use]
    pub const fn limit(self) -> u16 {
        self.limit
    }

    #[doc = r" Native page offset."]
    #[must_use]
    pub const fn offset(self) -> u64 {
        self.offset
    }
}

impl fmt::Debug for PaymentPage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PaymentPage([redacted])")
    }
}

#[doc = r" Closed Phoenixd GET-only request set."]
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    #[doc = r" One bounded received incoming-payment page."]
    IncomingPayments(PaymentPage),
    #[doc = r" One bounded successful outgoing-payment page; pending attempts are excluded."]
    OutgoingPayments(PaymentPage),
}

impl Request {
    #[doc = r" Fixed HTTP path, never arbitrary caller-supplied method text."]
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
