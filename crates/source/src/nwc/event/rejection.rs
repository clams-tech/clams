#![doc = "NWC event rejection reasons and causes."]
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;

type Cause = Box<dyn Error + Send + Sync>;

#[doc = r" Closed rejection reason with the optional parser or crypto error that produced it."]
pub struct Rejection {
    reason: RejectionReason,
    cause: Option<Cause>,
}

impl Rejection {
    #[doc = r" Returns a mapper that keeps the underlying error as the rejection's cause."]
    pub fn caused_by<E: Error + Send + Sync + 'static>(
        reason: RejectionReason,
    ) -> impl FnOnce(E) -> Self {
        move |cause| Self {
            reason,
            cause: Some(Box::new(cause)),
        }
    }
}

impl From<RejectionReason> for Rejection {
    fn from(reason: RejectionReason) -> Self {
        Self {
            reason,
            cause: None,
        }
    }
}

#[doc = r" Event rejected after receiving untrusted event bytes."]
#[doc = r""]
#[doc = r" Exact bounded bytes remain available for archival, but formatting this value"]
#[doc = r" never exposes event content, identifiers, keys, or tags. The parser or crypto"]
#[doc = r" error that caused the rejection, when any, is available only through"]
#[doc = r" [`std::error::Error::source`]."]
pub struct RejectedEvent {
    reason: RejectionReason,
    raw_event: Option<Vec<u8>>,
    cause: Option<Cause>,
}

impl RejectedEvent {
    #[doc = r" Builds a failure that retains `raw_event` as given."]
    #[must_use]
    pub fn new(rejection: impl Into<Rejection>, raw_event: Option<Vec<u8>>) -> Self {
        let Rejection { reason, cause } = rejection.into();
        Self {
            reason,
            raw_event,
            cause,
        }
    }

    #[doc = r" Builds a failure that retains `event_bytes` only when they fit the signed-event bound."]
    #[must_use]
    pub fn retaining(rejection: impl Into<Rejection>, event_bytes: &[u8]) -> Self {
        Self::new(
            rejection,
            (event_bytes.len() <= crate::nwc::MAX_SIGNED_EVENT_BYTES).then(|| event_bytes.to_vec()),
        )
    }

    #[doc = r" Closed reason safe for diagnostics."]
    #[must_use]
    pub const fn reason(&self) -> RejectionReason {
        self.reason
    }

    #[doc = r" Exact rejected event bytes when they fit the retention bound."]
    #[must_use]
    pub fn raw_event(&self) -> Option<&[u8]> {
        self.raw_event.as_deref()
    }
}

impl fmt::Debug for RejectedEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RejectedEvent")
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for RejectedEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.reason.fmt(formatter)
    }
}

impl Error for RejectedEvent {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| -> &(dyn Error + 'static) { cause })
    }
}

#[doc = r" Closed event rejection reasons with no untrusted values."]
#[doc = r" Serialization uses stable `snake_case` names for durable rejection reasons."]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename = "NwcRejectionReason", rename_all = "snake_case")]
pub enum RejectionReason {
    #[doc = r" Caller-supplied observation or receipt second was zero."]
    #[error("invalid NWC observation time")]
    InvalidTime,
    #[doc = r" Exact signed-event JSON exceeded its byte bound."]
    #[error("NWC signed event exceeds byte limit")]
    EventTooLarge,
    #[doc = r" Signed-event JSON was malformed or had an invalid field."]
    #[error("invalid NWC signed event JSON")]
    InvalidEvent,
    #[doc = r" Event or tag count/size exceeded a structural bound."]
    #[error("NWC event structure exceeds limits")]
    EventStructureTooLarge,
    #[doc = r" Event kind was not the required NWC kind."]
    #[error("NWC event kind mismatch")]
    WrongKind,
    #[doc = r" Info event did not advertise NIP-44 v2 exactly once."]
    #[error("NWC info event does not support NIP-44 v2")]
    MissingNip44V2,
    #[doc = r" A mandatory event tag was missing, malformed, or duplicated."]
    #[error("invalid NWC event tags")]
    InvalidTags,
    #[doc = r" Response recipient did not equal the prepared client key."]
    #[error("NWC response recipient mismatch")]
    WrongRecipient,
    #[doc = r" Response request reference did not equal the prepared request ID."]
    #[error("NWC response request reference mismatch")]
    WrongRequest,
    #[doc = r" Runtime credentials did not match the prepared client key."]
    #[error("NWC credential does not match prepared request")]
    CredentialMismatch,
    #[doc = r" An explicit response cipher was not the prepared NIP-44 v2 cipher."]
    #[error("unsupported NWC response cipher")]
    UnsupportedCipher,
    #[doc = r" Response receipt was outside the prepared request lifetime."]
    #[error("NWC response arrived outside request lifetime")]
    RequestExpired,
    #[doc = r" Encoded NIP-44 content exceeded the pre-decryption bound."]
    #[error("NWC encrypted response exceeds byte limit")]
    CiphertextTooLarge,
    #[doc = r" Native NIP-44 authentication or decryption failed."]
    #[error("invalid NWC encrypted response")]
    Decryption,
    #[doc = r" Decrypted plaintext exceeded the fixed source boundary."]
    #[error("NWC decrypted response exceeds byte limit")]
    PlaintextTooLarge,
}
