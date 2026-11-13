#![doc = r" Relay call, prepare and send request types."]
use crate::NwcCredential;
pub use crate::{
    BootstrapExchange, CompletedRelayCall, PreparedRelayRequest, RelayTransportReceipt,
};
use clams_source::nwc::Request;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

#[doc = r" Inputs for one closed request on an exclusive session."]
pub struct RelayCallRequest<'a> {
    pub(crate) credential: &'a NwcCredential,
    pub(crate) request: Request,
    pub(crate) deadline: Instant,
    pub(crate) cancel: &'a CancellationToken,
}

impl<'a> RelayCallRequest<'a> {
    #[doc = r" Constructs one request attempt with an explicit monotonic deadline."]
    #[must_use]
    pub const fn new(
        credential: &'a NwcCredential,
        request: Request,
        deadline: Instant,
        cancel: &'a CancellationToken,
    ) -> Self {
        Self {
            credential,
            request,
            deadline,
            cancel,
        }
    }
}

#[doc = r" Inputs for effectfully signing one closed request without relay I/O."]
pub struct RelayPrepareRequest<'a> {
    pub(crate) credential: &'a NwcCredential,
    pub(crate) request: Request,
}

impl<'a> RelayPrepareRequest<'a> {
    #[doc = r" Constructs one request-preparation operation."]
    #[must_use]
    pub const fn new(credential: &'a NwcCredential, request: Request) -> Self {
        Self {
            credential,
            request,
        }
    }
}

#[doc = r" Inputs that consume and publish one same-session prepared request."]
pub struct RelaySendRequest<'a> {
    pub(crate) credential: &'a NwcCredential,
    pub(crate) prepared: PreparedRelayRequest,
    pub(crate) deadline: Instant,
    pub(crate) cancel: &'a CancellationToken,
}

impl<'a> RelaySendRequest<'a> {
    #[doc = r" Constructs one exclusive publication attempt."]
    #[must_use]
    pub const fn new(
        credential: &'a NwcCredential,
        prepared: PreparedRelayRequest,
        deadline: Instant,
        cancel: &'a CancellationToken,
    ) -> Self {
        Self {
            credential,
            prepared,
            deadline,
            cancel,
        }
    }
}
