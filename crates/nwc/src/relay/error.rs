#![doc = r" Relay connect and call failure kinds with their causes."]
use super::model::RelayTransportReceipt;
use crate::{DecryptedResponse, InfoEvent, PreparedRequest};
use clams_source::nwc::RejectedEvent;
use std::fmt;
use std::num::TryFromIntError;
use tokio::time::error::Elapsed;
use tokio_rustls::rustls::{Error as TlsError, pki_types::pem::Error as PemError};

pub use crate::RelayCallFailure;

pub(crate) type Cause = Box<dyn std::error::Error + Send + Sync>;

impl RelayCallFailure {
    pub(crate) fn caused_by(mut self, cause: Option<Cause>) -> Self {
        self.cause = cause;
        self
    }
}

#[doc = r" Safe closed reason an NWC relay connection could not become usable."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RelayConnectFailureKind {
    #[doc = r" Checked configuration or time input was invalid."]
    #[error("invalid NWC relay connection input")]
    InvalidInput,
    #[doc = r" An onion relay was requested without an explicit `SOCKS5h` Tor proxy."]
    #[error("NWC onion relay requires an explicit SOCKS5h Tor proxy")]
    TorProxyRequired,
    #[doc = r" DNS resolution failed or returned no bounded address."]
    #[error("NWC relay DNS resolution failed")]
    Dns,
    #[doc = r" No resolved socket address established TCP."]
    #[error("NWC relay TCP connection failed")]
    Tcp,
    #[doc = r" TLS setup, certificate, or hostname verification failed."]
    #[error("NWC relay TLS authentication failed")]
    Tls,
    #[doc = r" WebSocket upgrade or bounded stream I/O failed."]
    #[error("NWC relay WebSocket connection failed")]
    WebSocket,
    #[doc = r" The single operation deadline elapsed."]
    #[error("NWC relay connection deadline elapsed")]
    Deadline,
    #[doc = r" The caller canceled the operation."]
    #[error("NWC relay connection canceled")]
    Canceled,
    #[doc = r" The relay requested unsupported NIP-42 authentication."]
    #[error("NWC relay requires unsupported NIP-42 authentication")]
    AuthenticationUnsupported,
    #[doc = r" Relay messages disagreed with the closed protocol state."]
    #[error("invalid NWC relay protocol sequence")]
    Protocol,
    #[doc = r" No accepted NIP-44-v2 info event was returned."]
    #[error("NWC relay returned no usable wallet info event")]
    MissingInfo,
    #[doc = r" A delivered wallet event was rejected before decoding."]
    #[error("NWC wallet event was rejected")]
    EventRejected,
    #[doc = r" Native request preparation or read-only authorization failed."]
    #[error("NWC bootstrap authority failed")]
    Authority,
    #[doc = r" Bootstrap response is valid but the resulting session is unusable."]
    #[error("NWC bootstrap completed but relay session is unusable")]
    CompletedUnusable,
}

#[doc = r" Connection failure with any bounded bootstrap exchange retained."]
#[doc = r""]
#[doc = r" [`std::error::Error::source`] may expose transport details such as hostnames;"]
#[doc = r" callers must not show it to users."]
pub struct RelayConnectFailure {
    pub(crate) kind: RelayConnectFailureKind,
    pub(crate) candidates: Vec<InfoEvent>,
    pub(crate) selected: Option<usize>,
    pub(crate) prepared: Option<Box<PreparedRequest>>,
    pub(crate) response: Option<Box<DecryptedResponse>>,
    pub(crate) receipt: Option<RelayTransportReceipt>,
    pub(crate) rejected: Option<Box<RejectedEvent>>,
    pub(crate) cause: Option<Cause>,
}

impl RelayConnectFailure {
    pub(crate) fn caused_by(mut self, cause: Option<Cause>) -> Self {
        self.cause = cause;
        self
    }

    #[doc = r" Safe reason with no endpoint, key, event, or payload data."]
    #[must_use]
    pub const fn kind(&self) -> RelayConnectFailureKind {
        self.kind
    }

    #[doc = r" Delivered info candidates received before failure."]
    #[must_use]
    pub fn info_candidates(&self) -> &[InfoEvent] {
        &self.candidates
    }

    #[doc = r" Selected candidate index, when selection completed."]
    #[must_use]
    pub const fn selected_info_index(&self) -> Option<usize> {
        self.selected
    }

    #[doc = r" Exact prepared `get_info` request, when preparation completed."]
    #[must_use]
    pub fn prepared_get_info(&self) -> Option<&PreparedRequest> {
        self.prepared.as_deref()
    }

    #[doc = r" Decrypted `get_info` response retained despite later failure."]
    #[must_use]
    pub fn get_info_response(&self) -> Option<&DecryptedResponse> {
        self.response.as_deref()
    }

    #[doc = r" Relay delivery receipt when a wallet response was decrypted."]
    #[must_use]
    pub const fn transport_receipt(&self) -> Option<RelayTransportReceipt> {
        self.receipt
    }

    #[doc = r" Rejected event retaining bounded exact rejected event bytes."]
    #[must_use]
    pub fn rejected_event(&self) -> Option<&RejectedEvent> {
        self.rejected.as_deref()
    }
}

impl fmt::Debug for RelayConnectFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayConnectFailure")
            .field("kind", &self.kind)
            .field("info_candidates", &self.candidates.len())
            .field("selected", &self.selected)
            .field("prepared", &self.prepared.is_some())
            .field("response", &self.response.is_some())
            .field("receipt", &self.receipt)
            .field("rejected", &self.rejected.is_some())
            .field("cause", &self.cause.is_some())
            .finish()
    }
}

impl fmt::Display for RelayConnectFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(formatter)
    }
}

impl std::error::Error for RelayConnectFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| -> &(dyn std::error::Error + 'static) { cause })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum StopReason {
    #[error("NWC relay operation deadline elapsed")]
    Deadline,
    #[error("NWC relay operation canceled")]
    Canceled,
}

impl From<Elapsed> for StopReason {
    fn from(_: Elapsed) -> Self {
        Self::Deadline
    }
}

#[doc = r" Internal protocol failure categories exposed only as safe closed values."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum RelayProtocolFailure {
    #[error("unexpected NWC relay message")]
    UnexpectedMessage,
    #[error("NWC relay exposed message limit exhausted")]
    MessageLimit,
    #[error("NWC relay stream ended")]
    Transport,
}

#[doc = r" Invalid relay configuration or operation bounds."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum RelayConfigError {
    #[doc = r" Relay set must contain one to four entries."]
    #[error("NWC relay set requires one to four endpoints")]
    InvalidRelayCount,
    #[doc = r" Relay URLs must be unique."]
    #[error("duplicate NWC relay endpoint")]
    DuplicateRelay,
    #[doc = r" Selected index is outside the configured relay set."]
    #[error("invalid NWC relay selection")]
    InvalidRelaySelection,
    #[doc = r" Selected index does not fit the persisted selection width."]
    #[error("NWC relay selection is out of range")]
    RelaySelectionRange(#[source] TryFromIntError),
    #[doc = r" Additional root PEM is empty, oversized, or holds too many certificates."]
    #[error("invalid NWC relay root certificates")]
    InvalidRootCertificates,
    #[doc = r" Additional root PEM is malformed."]
    #[error("malformed NWC relay root certificate PEM")]
    RootCertificatePem(#[source] PemError),
    #[doc = r" A parsed additional root certificate was rejected as a trust anchor."]
    #[error("NWC relay root certificate rejected")]
    RootCertificateRejected(#[source] TlsError),
    #[doc = r" Explicit Unix time or monotonic deadline is outside the profile."]
    #[error("invalid NWC relay operation time")]
    InvalidOperationTime,
}

impl PartialEq for RelayConfigError {
    fn eq(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl Eq for RelayConfigError {}
