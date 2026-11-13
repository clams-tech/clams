#![doc = r" Reusable relay session with its call count and deadline accounting."]
use super::{
    budget::BudgetedIo,
    config::validate_call_deadline,
    error::RelayCallFailure,
    exchange::exchange,
    exchange_state::{Acknowledgement, CloseStatus, ExchangeCompletion},
    model::{
        BootstrapExchange, CompletedRelayCall, PreparedRelayRequest, RelayCallRequest,
        RelayPrepareRequest, RelaySendRequest, RelayTransportReceipt,
    },
};
use crate::{PreparedAuthority, PreparedRequest, prepare_request, read_response};
use clams_source::nwc::{
    Limits, MAX_SESSION_CALLS, RelayAcknowledgement, RelayCallFailureKind, RelayCloseStatus,
    RelayEndpoint, RequestTtl,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::Instant,
};
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;

pub(crate) type RelaySocket = WebSocketStream<BudgetedIo<TlsStream<TcpStream>>>;

#[doc = r" One non-cloneable exclusive session to one selected relay."]
pub struct NwcRelaySession {
    pub(crate) endpoint: RelayEndpoint,
    pub(crate) socket: RelaySocket,
    pub(crate) bootstrap: BootstrapExchange,
    pub(crate) request_ttl: RequestTtl,
    pub(crate) source_limits: Limits,
    pub(crate) clock: ObservationClock,
    pub(crate) monotonic_deadline: Instant,
    pub(crate) calls: u16,
    pub(crate) pending_generation: Option<u16>,
    pub(crate) poisoned: bool,
}


impl NwcRelaySession {
    #[doc = r" Exact selected endpoint."]
    #[must_use]
    pub const fn endpoint(&self) -> &RelayEndpoint {
        &self.endpoint
    }

    #[doc = r" Complete bootstrap exchange retained for caller archival."]
    #[must_use]
    pub const fn bootstrap(&self) -> &BootstrapExchange {
        &self.bootstrap
    }

    #[doc = r" Number of exchanges consumed, including the bootstrap `get_info` call."]
    #[must_use]
    pub const fn call_count(&self) -> u16 {
        self.calls
    }

    #[doc = r" Whether this live session may prepare another request without network I/O."]
    #[must_use]
    pub fn can_prepare(&self) -> bool {
        session_can_prepare(
            self.poisoned,
            self.pending_generation,
            self.calls,
            self.monotonic_deadline,
            Instant::now(),
        )
    }

    #[doc = r" Effectfully encrypts and signs one authorized request without relay I/O."]
    #[doc = r""]
    #[doc = r" Callers durably archive the returned exact record before invoking"]
    #[doc = r" [`Self::send_prepared`]. Only that method can publish the wrapper."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects unavailable sessions, another outstanding preparation, expired"]
    #[doc = r" authority, mismatched credentials, and native preparation failure."]
    pub fn prepare(
        &mut self,
        request: RelayPrepareRequest<'_>,
    ) -> Result<PreparedRelayRequest, RelayCallFailure> {
        let now = Instant::now();
        if self.poisoned
            || self.pending_generation.is_some()
            || self.calls >= MAX_SESSION_CALLS
            || now >= self.monotonic_deadline
        {
            return Err(call_failure(
                RelayCallFailureKind::SessionUnavailable,
                None,
                None,
            ));
        }
        let prepared = prepare_request(
            request.credential,
            self.bootstrap.authorization(),
            request.request,
            self.clock.now(),
            self.request_ttl,
        )
        .map_err(|error| {
            call_failure(RelayCallFailureKind::Preparation, None, None)
                .caused_by(Some(Box::new(error)))
        })?;
        let generation = next_call_generation(self.calls)
            .ok_or_else(|| call_failure(RelayCallFailureKind::SessionUnavailable, None, None))?;
        self.calls = generation;
        self.pending_generation = Some(generation);
        Ok(PreparedRelayRequest {
            prepared,
            session_marker: self.bootstrap.authorization().get_info_response_id(),
            generation,
        })
    }

    #[doc = r" Publishes precisely one request previously prepared by this live session."]
    #[doc = r""]
    #[doc = r" Callers must commit the borrowed exact record before this call."]
    #[doc = r" Cancellation from the first publication poll is indeterminate and never"]
    #[doc = r" causes automatic replay."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects another session's wrapper, stale authority or request lifetime,"]
    #[doc = r" mismatched credentials, invalid deadlines, and bounded relay failures."]
    pub async fn send_prepared(
        &mut self,
        request: RelaySendRequest<'_>,
    ) -> Result<CompletedRelayCall, RelayCallFailure> {
        let started = Instant::now();
        if self.poisoned || started >= self.monotonic_deadline {
            return Err(call_failure(
                RelayCallFailureKind::SessionUnavailable,
                Some(request.prepared.prepared),
                None,
            ));
        }
        if !self.same_session_request(&request.prepared, request.credential) {
            self.poisoned = true;
            return Err(call_failure(
                RelayCallFailureKind::InvalidInput,
                Some(request.prepared.prepared),
                None,
            ));
        }
        self.pending_generation = None;
        let prepared = request.prepared.prepared;
        let now_unix = self.clock.now();
        if validate_call_deadline(started, request.deadline, self.monotonic_deadline).is_err()
            || !request_time_is_current(
                prepared.event().created_at(),
                prepared.expires_at(),
                now_unix,
            )
        {
            return Err(call_failure(
                RelayCallFailureKind::InvalidInput,
                Some(prepared),
                None,
            ));
        }
        let clock = self.clock;
        let result = exchange(
            &mut self.socket,
            &prepared,
            request.credential.client_pubkey(),
            request.deadline,
            request.cancel,
            |raw| {
                read_response(
                    request.credential,
                    &prepared,
                    raw,
                    clock.now(),
                    self.source_limits,
                )
            },
        )
        .await;
        match result {
            Ok(completion) => {
                let receipt = receipt(&self.socket, &completion);
                if !completion.reusable {
                    self.poisoned = true;
                }
                Ok(CompletedRelayCall {
                    prepared,
                    response: completion.response,
                    receipt,
                })
            }
            Err(failure) => {
                self.poisoned = true;
                Err(call_failure(failure.kind, Some(prepared), failure.rejected)
                    .caused_by(failure.cause))
            }
        }
    }

    #[doc = r" Convenience composition of preparation and publication."]
    #[doc = r""]
    #[doc = r" Durable fetch must call [`Self::prepare`], persist the exact"]
    #[doc = r" prepared record, then call [`Self::send_prepared`] instead."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same preparation and publication failures as the split API."]
    pub async fn call(
        &mut self,
        request: RelayCallRequest<'_>,
    ) -> Result<CompletedRelayCall, RelayCallFailure> {
        let prepared = self.prepare(RelayPrepareRequest::new(
            request.credential,
            request.request,
        ))?;
        self.send_prepared(RelaySendRequest::new(
            request.credential,
            prepared,
            request.deadline,
            request.cancel,
        ))
        .await
    }

    fn same_session_request(
        &self,
        request: &PreparedRelayRequest,
        credential: &crate::NwcCredential,
    ) -> bool {
        let prepared = &request.prepared;
        let authority = self.bootstrap.authorization();
        self.pending_generation == Some(request.generation)
            && request.session_marker == authority.get_info_response_id()
            && prepared.service_pubkey == authority.service_pubkey
            && prepared.client_pubkey == credential.client_pubkey()
            && prepared.client_pubkey == authority.client_pubkey
            && prepared.authority
                == (PreparedAuthority::Authorized {
                    info_event_id: self.bootstrap.selected_info().event().event_id(),
                    get_info_response_id: authority.get_info_response_id(),
                    authorized_at: authority.authorized_at(),
                    expires_at: authority.expires_at(),
                })
    }
}

fn session_can_prepare(
    poisoned: bool,
    pending_generation: Option<u16>,
    calls: u16,
    deadline: Instant,
    now: Instant,
) -> bool {
    !poisoned && pending_generation.is_none() && calls < MAX_SESSION_CALLS && now < deadline
}

pub(crate) const fn next_call_generation(consumed: u16) -> Option<u16> {
    if consumed >= MAX_SESSION_CALLS {
        None
    } else {
        consumed.checked_add(1)
    }
}

pub(crate) const fn request_time_is_current(created_at: u64, expires_at: u64, now: u64) -> bool {
    now >= created_at && now <= expires_at
}

#[derive(Clone, Copy)]
pub(crate) struct ObservationClock {
    unix: u64,
    started: Instant,
}

impl ObservationClock {
    pub(crate) const fn new(unix: u64, started: Instant) -> Self {
        Self { unix, started }
    }

    pub(crate) fn now(self) -> u64 {
        self.at(Instant::now())
    }

    pub(crate) const fn started(self) -> Instant {
        self.started
    }

    pub(crate) fn at(self, now: Instant) -> u64 {
        let elapsed = now.duration_since(self.started);
        let seconds = elapsed
            .as_secs()
            .checked_add(u64::from(elapsed.subsec_nanos() != 0));
        seconds
            .and_then(|value| self.unix.checked_add(value))
            .unwrap_or(0)
    }
}

pub(crate) fn receipt<S>(
    socket: &WebSocketStream<BudgetedIo<S>>,
    completion: &ExchangeCompletion,
) -> RelayTransportReceipt
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (read, written) = socket.get_ref().totals();
    RelayTransportReceipt {
        acknowledgement: match completion.acknowledgement {
            Acknowledgement::Accepted => RelayAcknowledgement::Accepted,
            Acknowledgement::Rejected => RelayAcknowledgement::Rejected,
            Acknowledgement::Missing => RelayAcknowledgement::Missing,
        },
        close: match completion.close {
            CloseStatus::Sent => RelayCloseStatus::Sent,
            CloseStatus::Failed => RelayCloseStatus::Failed,
            CloseStatus::NotSent => RelayCloseStatus::NotSent,
        },
        total_read_bytes: read,
        total_written_bytes: written,
        reusable_session: completion.reusable,
    }
}

fn call_failure(
    kind: RelayCallFailureKind,
    prepared: Option<PreparedRequest>,
    rejected: Option<clams_source::nwc::RejectedEvent>,
) -> RelayCallFailure {
    RelayCallFailure {
        kind,
        prepared: prepared.map(Box::new),
        rejected: rejected.map(Box::new),
        cause: None,
    }
}
