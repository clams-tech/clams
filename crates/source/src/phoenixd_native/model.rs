#![doc = "phoenixd native response and hash types."]
use std::fmt;

use super::Profile;

#[doc = r" Decoded observations bound to the exact caller-retained response body."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedResponse<'a> {
    #[doc = r" Exact API schema profile supplied to decoding and required for replay."]
    pub profile: Profile,
    #[doc = r" Typed observation or payment page."]
    pub response: Response<'a>,
}

#[doc = r" Native observations. No variant establishes ownership or completeness."]
#[derive(Clone, PartialEq, Eq)]
pub enum Response<'a> {
    #[doc = r" Received Lightning rows only; on-chain swap-ins are omitted by Phoenixd."]
    IncomingPage(PaymentPage<'a>),
    #[doc = r" Successful rows in provider order, which is not stable."]
    OutgoingPage(PaymentPage<'a>),
}

#[doc = r" Canonical 32-byte native hash as serialized by Phoenixd."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NativeHash32(#[doc = r" Exact decoded native hash bytes."] pub [u8; 32]);

#[doc = r" Source-native payment identity, never inferred from amounts or ordering."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PaymentIdentity {
    #[doc = r" Incoming identity from exact `paymentHash` bytes."]
    Incoming(NativeHash32),
    #[doc = r" Outgoing identity from exact `paymentId` UUID big-endian bytes."]
    Outgoing([u8; 16]),
}

#[doc = r" Half-open range of one record inside the retained response body."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteRange {
    #[doc = r" First byte of the exact JSON value."]
    pub start: u32,
    #[doc = r" First byte after the exact JSON value."]
    pub end: u32,
}

#[doc = r" Bounded page where every source array entry remains review evidence."]
#[derive(Clone, PartialEq, Eq)]
pub struct PaymentPage<'a> {
    pub(crate) records: Vec<ReviewRecord<'a>>,
    pub(crate) fills_limit: bool,
}

impl<'a> PaymentPage<'a> {
    #[doc = r" Exact source entries in provider-returned order, including invalid rows."]
    #[must_use]
    pub fn records(&self) -> &[ReviewRecord<'a>] {
        &self.records
    }

    #[doc = r" Whether the page filled the requested limit; never completeness proof."]
    #[must_use]
    pub const fn fills_limit(&self) -> bool {
        self.fills_limit
    }
}
impl fmt::Debug for PaymentPage<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PaymentPage([redacted])")
    }
}

#[doc = r" Typed whole-satoshi fields of one structurally valid native payment row."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRow {
    #[doc = r" Source-native identity."]
    pub identity: PaymentIdentity,
    #[doc = r" Native `subType` label."]
    pub subtype: String,
    #[doc = r" Lightning payment hash; outgoing on-chain subtypes have none."]
    pub payment_hash: Option<NativeHash32>,
    #[doc = r" Whether Phoenixd marks the payment as paid."]
    pub is_paid: bool,
    #[doc = r" Whole satoshis received (incoming) or sent including fees (outgoing)."]
    pub amount_sat: u64,
    #[doc = r" Native fees in millisatoshis."]
    pub fees_msat: u64,
    #[doc = r" Creation time in Unix milliseconds."]
    pub created_at: u64,
    #[doc = r" Completion time in Unix milliseconds."]
    pub completed_at: Option<u64>,
}

impl PaymentRow {
    #[doc = r" Lossless creation timestamp preserved at millisecond precision, when representable."]
    #[must_use]
    pub fn created_at_timestamp(&self) -> Option<crate::Timestamp> {
        unix_ms_to_timestamp(self.created_at)
    }

    #[doc = r" Lossless completion timestamp preserved at millisecond precision, when present."]
    #[must_use]
    pub fn completed_at_timestamp(&self) -> Option<crate::Timestamp> {
        self.completed_at.and_then(unix_ms_to_timestamp)
    }
}

fn unix_ms_to_timestamp(ms: u64) -> Option<crate::Timestamp> {
    let Ok(secs) = i64::try_from(ms / 1_000) else {
        return None;
    };
    let Ok(nanos) = u32::try_from((ms % 1_000).checked_mul(1_000_000)?) else {
        return None;
    };
    let Ok(timestamp) = crate::Timestamp::new(secs, nanos) else {
        return None;
    };
    Some(timestamp)
}

#[doc = r" One exact native payment row with its typed fields when it is structurally valid."]
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewRecord<'a> {
    pub(crate) original: &'a [u8],
    pub(crate) byte_range: ByteRange,
    pub(crate) identity: Option<PaymentIdentity>,
    pub(crate) reason: PaymentReviewReason,
    pub(crate) payment: Option<PaymentRow>,
}

impl<'a> ReviewRecord<'a> {
    #[doc = r" Exact object/value bytes, preserving whitespace and number spelling."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Exact location inside the caller-retained response body."]
    #[must_use]
    pub const fn byte_range(&self) -> ByteRange {
        self.byte_range
    }

    #[doc = r" Native identity when independently valid, even if other fields fail."]
    #[must_use]
    pub const fn identity(&self) -> Option<PaymentIdentity> {
        self.identity
    }

    #[doc = r" Why this record is not a plain valid payment row."]
    #[must_use]
    pub const fn reason(&self) -> PaymentReviewReason {
        self.reason
    }

    #[doc = r" Typed whole-satoshi fields, present exactly when the row is structurally valid."]
    #[must_use]
    pub const fn payment(&self) -> Option<&PaymentRow> {
        self.payment.as_ref()
    }
}
impl fmt::Debug for ReviewRecord<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ReviewRecord([redacted])")
    }
}

#[doc = r" Closed review classifications; original bytes retain unsupported detail."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentReviewReason {
    #[doc = r" Valid v0.9.1 shape, but principal was truncated to whole satoshis."]
    LossyAmount,
    #[doc = r" Record is not a valid unique-key v0.9.1 object or has malformed fields."]
    MalformedRecord,
    #[doc = r" Native payment identity is absent."]
    MissingIdentity,
    #[doc = r" Native payment hash or UUID is malformed or noncanonical."]
    InvalidIdentity,
    #[doc = r" Native sealed-class `type` discriminator is absent."]
    MissingDiscriminator,
    #[doc = r" Native sealed-class `type` discriminator is unsupported here."]
    UnsupportedDiscriminator,
    #[doc = r" Native payment subtype is absent."]
    MissingSubtype,
    #[doc = r" Native payment subtype is not part of the pinned profile."]
    UnsupportedSubtype,
    #[doc = r" The same source-native identity appeared earlier in this page."]
    DuplicateIdentity,
}

impl fmt::Debug for Response<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::IncomingPage(_) => "IncomingPage",
            Self::OutgoingPage(_) => "OutgoingPage",
        };
        formatter.debug_struct(name).finish_non_exhaustive()
    }
}
