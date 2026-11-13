#![doc = r" Failure of a relay call with its kind and any prepared request or rejected event."]
use crate::PreparedRequest;
use clams_source::nwc::RejectedEvent;
use clams_source::nwc::RelayCallFailureKind;
use std::error::Error;
use std::fmt;

#[doc = r" Call failure retaining exact prepared and rejected-event record."]
#[doc = r""]
#[doc = r" [`std::error::Error::source`] may expose transport details such as hostnames;"]
#[doc = r" callers must not show it to users."]
pub struct RelayCallFailure {
    pub(crate) kind: RelayCallFailureKind,
    pub(crate) prepared: Option<Box<PreparedRequest>>,
    pub(crate) rejected: Option<Box<RejectedEvent>>,
    pub(crate) cause: Option<Box<dyn Error + Send + Sync>>,
}

impl RelayCallFailure {
    #[doc = r" Safe closed failure reason."]
    #[must_use]
    pub const fn kind(&self) -> RelayCallFailureKind {
        self.kind
    }

    #[doc = r" Exact prepared request, when preparation completed."]
    #[must_use]
    pub fn prepared(&self) -> Option<&PreparedRequest> {
        self.prepared.as_deref()
    }

    #[doc = r" Rejected exact signed event, when a delivered event was rejected."]
    #[must_use]
    pub fn rejected_event(&self) -> Option<&RejectedEvent> {
        self.rejected.as_deref()
    }
}

impl fmt::Debug for RelayCallFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayCallFailure")
            .field("kind", &self.kind)
            .field("prepared", &self.prepared.is_some())
            .field("rejected", &self.rejected.is_some())
            .field("cause", &self.cause.is_some())
            .finish()
    }
}

impl fmt::Display for RelayCallFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(formatter)
    }
}

impl Error for RelayCallFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| -> &(dyn Error + 'static) { cause })
    }
}
