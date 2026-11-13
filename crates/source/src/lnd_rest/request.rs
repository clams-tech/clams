#![doc = "LND REST invoice, payment and forward page requests."]
use super::{ChannelSnapshotRequest, MAX_PAGE_RECORDS, TransactionPageRequest};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::fmt;

#[doc = r" A bounded forward invoice request; the native add-index offset is exclusive. A pending-only"]
#[doc = r" request lists just the invoices LND still holds open or accepted."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct InvoicePageRequest {
    index_offset: u64,
    limit: u16,
    pending_only: bool,
}

#[doc = r" A bounded forward payment request; the native payment-index offset is exclusive."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PaymentPageRequest {
    index_offset: u64,
    limit: u16,
}

#[doc = r" Resume position for LND's inclusive whole-second forwarding-history query."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ForwardPageCursor {
    last_timestamp_ns: u64,
    offset_in_second: u32,
}

impl ForwardPageCursor {
    #[doc = r" Initial forwarding-history position at the Unix epoch."]
    pub const FIRST: Self = Self {
        last_timestamp_ns: 0,
        offset_in_second: 0,
    };

    #[doc = r" Constructs a checked forwarding-history cursor."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a half-initialized pair or a timestamp outside LND's signed"]
    #[doc = r" `UnixNano` domain."]
    pub const fn new(
        last_timestamp_ns: u64,
        offset_in_second: u32,
    ) -> Result<Self, ForwardRequestError> {
        if (last_timestamp_ns == 0) != (offset_in_second == 0)
            || last_timestamp_ns > i64::MAX.cast_unsigned()
        {
            return Err(ForwardRequestError::InvalidCursor);
        }
        Ok(Self {
            last_timestamp_ns,
            offset_in_second,
        })
    }

    #[doc = r" Exact last accepted native forwarding timestamp, in nanoseconds."]
    #[must_use]
    pub const fn last_timestamp_ns(&self) -> u64 {
        self.last_timestamp_ns
    }

    #[doc = r" Number of already accepted keys in the inclusive start second."]
    #[must_use]
    pub const fn offset_in_second(&self) -> u32 {
        self.offset_in_second
    }

    #[doc = r" Inclusive whole-second start sent to LND."]
    #[must_use]
    pub const fn start_time(&self) -> u64 {
        self.last_timestamp_ns / 1_000_000_000
    }
}
impl fmt::Debug for ForwardPageCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForwardPageCursor([redacted])")
    }
}

#[doc = r" A bounded LND forwarding-history page request."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ForwardPageRequest {
    cursor: ForwardPageCursor,
    end_time: u64,
    limit: u16,
}

impl ForwardPageRequest {
    #[doc = r" Constructs one request inside a fixed inclusive run boundary."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an invalid limit, a zero or unrepresentable end second, or a"]
    #[doc = r" cursor later than the fixed end boundary."]
    pub const fn new(
        cursor: ForwardPageCursor,
        end_time: u64,
        limit: u16,
    ) -> Result<Self, ForwardRequestError> {
        if limit == 0 || limit > MAX_PAGE_RECORDS {
            return Err(ForwardRequestError::InvalidLimit);
        }
        if end_time == 0 || end_time > i64::MAX.cast_unsigned() / 1_000_000_000 {
            return Err(ForwardRequestError::InvalidEndTime);
        }
        if cursor.last_timestamp_ns > end_time.saturating_mul(1_000_000_000) {
            return Err(ForwardRequestError::InvalidRange);
        }
        Ok(Self {
            cursor,
            end_time,
            limit,
        })
    }

    #[doc = r" Local resume cursor used to validate strict cross-page order."]
    #[must_use]
    pub const fn cursor(&self) -> ForwardPageCursor {
        self.cursor
    }

    #[doc = r" Inclusive whole-second request start."]
    #[must_use]
    pub const fn start_time(&self) -> u64 {
        self.cursor.start_time()
    }

    #[doc = r" Fixed inclusive whole-second run boundary."]
    #[must_use]
    pub const fn end_time(&self) -> u64 {
        self.end_time
    }

    #[doc = r" Native positional offset within the inclusive start second."]
    #[must_use]
    pub const fn index_offset(&self) -> u32 {
        self.cursor.offset_in_second
    }

    #[doc = r" Maximum returned record count."]
    #[must_use]
    pub const fn limit(&self) -> u16 {
        self.limit
    }
}
impl fmt::Debug for ForwardPageRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForwardPageRequest([redacted])")
    }
}

impl PaymentPageRequest {
    #[doc = r" Constructs a forward page request in LND's payment-index domain."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a record limit outside `1..=1000`. Offset zero starts from the"]
    #[doc = r" oldest retained payment; all other offsets exclude that payment index."]
    pub const fn new(index_offset: u64, limit: u16) -> Result<Self, RequestError> {
        if limit == 0 || limit > MAX_PAGE_RECORDS {
            return Err(RequestError);
        }
        Ok(Self {
            index_offset,
            limit,
        })
    }

    #[doc = r" Exclusive native payment-index offset."]
    #[must_use]
    pub const fn index_offset(&self) -> u64 {
        self.index_offset
    }

    #[doc = r" Alias for [`Self::index_offset`]."]
    #[must_use]
    pub const fn offset(&self) -> u64 {
        self.index_offset
    }

    #[doc = r" Maximum returned record count."]
    #[must_use]
    pub const fn limit(&self) -> u16 {
        self.limit
    }
}
impl fmt::Debug for PaymentPageRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaymentPageRequest([redacted])")
    }
}

impl InvoicePageRequest {
    #[doc = r" Constructs a forward page request in LND's add-index domain."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a record limit outside `1..=1000`. Offset zero starts from the"]
    #[doc = r" first invoice; all other offsets exclude the invoice at that index."]
    pub const fn new(index_offset: u64, limit: u16) -> Result<Self, RequestError> {
        if limit == 0 || limit > MAX_PAGE_RECORDS {
            return Err(RequestError);
        }
        Ok(Self {
            index_offset,
            limit,
            pending_only: false,
        })
    }

    #[doc = r" Constructs a page request that lists only invoices LND still holds open or accepted."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a record limit outside `1..=1000`."]
    pub const fn pending(index_offset: u64, limit: u16) -> Result<Self, RequestError> {
        match Self::new(index_offset, limit) {
            Ok(page) => Ok(Self {
                pending_only: true,
                ..page
            }),
            Err(error) => Err(error),
        }
    }

    #[doc = r" Whether LND is asked for open and accepted invoices only."]
    #[must_use]
    pub const fn pending_only(&self) -> bool {
        self.pending_only
    }

    #[doc = r" Exclusive native add-index offset."]
    #[must_use]
    pub const fn index_offset(&self) -> u64 {
        self.index_offset
    }

    #[doc = r" Alias for [`Self::index_offset`]."]
    #[must_use]
    pub const fn offset(&self) -> u64 {
        self.index_offset
    }

    #[doc = r" Maximum returned record count."]
    #[must_use]
    pub const fn limit(&self) -> u16 {
        self.limit
    }
}
impl fmt::Debug for InvoicePageRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InvoicePageRequest([redacted])")
    }
}

impl<'de> Deserialize<'de> for InvoicePageRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            index_offset: u64,
            limit: u16,
            #[serde(default)]
            pending_only: bool,
        }
        let value = Repr::deserialize(deserializer)?;
        if value.pending_only {
            Self::pending(value.index_offset, value.limit)
        } else {
            Self::new(value.index_offset, value.limit)
        }
        .map_err(de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for PaymentPageRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            index_offset: u64,
            limit: u16,
        }
        let value = Repr::deserialize(deserializer)?;
        Self::new(value.index_offset, value.limit).map_err(de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for ForwardPageCursor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            last_timestamp_ns: u64,
            offset_in_second: u32,
        }
        let value = Repr::deserialize(deserializer)?;
        Self::new(value.last_timestamp_ns, value.offset_in_second).map_err(de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for ForwardPageRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            cursor: ForwardPageCursor,
            end_time: u64,
            limit: u16,
        }
        let value = Repr::deserialize(deserializer)?;
        Self::new(value.cursor, value.end_time, value.limit).map_err(de::Error::custom)
    }
}

#[doc = r" Invalid paging input, with no input values in diagnostics."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("LND paging requires 1..=1000 records")]
pub struct RequestError;

#[doc = r" Invalid forwarding-history cursor, boundary, or page size."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ForwardRequestError {
    #[doc = r" Cursor timestamp and offset are not both zero or both positive, or the"]
    #[doc = r" timestamp exceeds LND's signed nanosecond range."]
    #[error("invalid LND forwarding cursor")]
    InvalidCursor,
    #[doc = r" Fixed end second is zero or cannot be converted to signed nanoseconds."]
    #[error("invalid LND forwarding end time")]
    InvalidEndTime,
    #[doc = r" Cursor lies beyond the fixed run boundary."]
    #[error("LND forwarding cursor exceeds end time")]
    InvalidRange,
    #[doc = r" Requested record count is outside `1..=1000`."]
    #[error("LND forwarding page requires 1..=1000 records")]
    InvalidLimit,
}

#[doc = r" The closed read-only surface of the LND REST fetch contract."]
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    #[doc = r" Inspect node identity, active Bitcoin network, and software version."]
    GetInfo,
    #[doc = r" Query forward invoices, excluding the supplied add-index offset."]
    ListInvoices(InvoicePageRequest),
    #[doc = r" Query forward payments, excluding the supplied payment-index offset."]
    ListPayments(PaymentPageRequest),
    #[doc = r" Query settled forwarding events inside a fixed inclusive time range."]
    ForwardingHistory(ForwardPageRequest),
    #[doc = r" Query wallet transactions from a fixed height through the current tip."]
    GetTransactions(TransactionPageRequest),
    #[doc = r" Query one bounded current open-channel snapshot."]
    ListChannels(ChannelSnapshotRequest),
    #[doc = r" Query one bounded current closed-channel snapshot."]
    ClosedChannels(ChannelSnapshotRequest),
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::GetInfo => "GetInfo",
            Self::ListInvoices(_) => "ListInvoices",
            Self::ListPayments(_) => "ListPayments",
            Self::ForwardingHistory(_) => "ForwardingHistory",
            Self::GetTransactions(_) => "GetTransactions",
            Self::ListChannels(_) => "ListChannels",
            Self::ClosedChannels(_) => "ClosedChannels",
        };
        f.debug_struct(name).finish_non_exhaustive()
    }
}
