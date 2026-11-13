#![doc = r" Exchange outcome types: acknowledgement, close status, completion and failure."]
use super::{
    error::{Cause, RelayProtocolFailure, StopReason},
    wire::ReceiveFailure,
};
use crate::{DecryptedResponse, InfoEvent};
use clams_source::nwc::{RejectedEvent, RelayCallFailureKind};
use std::error::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Acknowledgement {
    Accepted,
    Rejected,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseStatus {
    Sent,
    Failed,
    NotSent,
}

pub(crate) struct ExchangeCompletion {
    pub(crate) response: DecryptedResponse,
    pub(crate) acknowledgement: Acknowledgement,
    pub(crate) close: CloseStatus,
    pub(crate) reusable: bool,
}

pub(crate) struct ExchangeFailure {
    pub(crate) kind: RelayCallFailureKind,
    pub(crate) rejected: Option<RejectedEvent>,
    pub(crate) cause: Option<Cause>,
}

impl ExchangeFailure {
    fn new(kind: RelayCallFailureKind, cause: impl Error + Send + Sync + 'static) -> Self {
        Self {
            kind,
            rejected: None,
            cause: Some(Box::new(cause)),
        }
    }

    pub(crate) fn rejected(cause: impl Error + Send + Sync + 'static) -> Self {
        Self::new(RelayCallFailureKind::RelayRejected, cause)
    }

    pub(crate) fn unsupported_authentication() -> Self {
        Self::new(
            RelayCallFailureKind::AuthenticationUnsupported,
            RelayProtocolFailure::UnexpectedMessage,
        )
    }

    pub(crate) fn event_rejected(rejected: RejectedEvent) -> Self {
        Self {
            kind: RelayCallFailureKind::EventRejected,
            rejected: Some(rejected),
            cause: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InfoFailureKind {
    Stopped(StopReason),
    Protocol,
    AuthenticationUnsupported,
    Rejected,
}

#[derive(Debug)]
pub(crate) struct InfoFailure {
    pub(crate) kind: InfoFailureKind,
    pub(crate) candidates: Vec<InfoEvent>,
    pub(crate) rejected: Option<RejectedEvent>,
    pub(crate) cause: Option<Cause>,
}

impl InfoFailure {
    pub(crate) fn caused_by(mut self, cause: impl Error + Send + Sync + 'static) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }
}

pub(crate) const fn completed(
    response: DecryptedResponse,
    acknowledgement: Acknowledgement,
    close: CloseStatus,
    reusable: bool,
) -> ExchangeCompletion {
    ExchangeCompletion {
        response,
        acknowledgement,
        close,
        reusable,
    }
}

pub(crate) fn info_receive_failure(
    failure: ReceiveFailure,
    candidates: Vec<InfoEvent>,
) -> InfoFailure {
    let kind = match failure {
        ReceiveFailure::Stopped(reason) => InfoFailureKind::Stopped(reason),
        ReceiveFailure::Protocol(_) | ReceiveFailure::Transport(_) => InfoFailureKind::Protocol,
    };
    info_failure(kind, candidates, None).caused_by(failure)
}

pub(crate) const fn info_failure(
    kind: InfoFailureKind,
    candidates: Vec<InfoEvent>,
    rejected: Option<RejectedEvent>,
) -> InfoFailure {
    InfoFailure {
        kind,
        candidates,
        rejected,
        cause: None,
    }
}

pub(crate) fn protocol_failure(cause: impl Error + Send + Sync + 'static) -> ExchangeFailure {
    ExchangeFailure::new(RelayCallFailureKind::Protocol, cause)
}

pub(crate) fn before_publication_protocol() -> ExchangeFailure {
    before_publication_caused(RelayProtocolFailure::UnexpectedMessage)
}

pub(crate) fn before_publication_caused(
    cause: impl Error + Send + Sync + 'static,
) -> ExchangeFailure {
    ExchangeFailure::new(RelayCallFailureKind::BeforePublication, cause)
}

pub(crate) fn indeterminate_transport() -> ExchangeFailure {
    indeterminate_caused(RelayProtocolFailure::Transport)
}

pub(crate) fn indeterminate_caused(cause: impl Error + Send + Sync + 'static) -> ExchangeFailure {
    ExchangeFailure::new(RelayCallFailureKind::Indeterminate, cause)
}
