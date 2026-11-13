#![doc = r" Relay connection: TLS, WebSocket upgrade and wallet bootstrap orchestration."]
use super::{
    MAX_WEBSOCKET_MESSAGE_BYTES,
    budget::BudgetedIo,
    config::RelayConnectRequest,
    error::{RelayConnectFailure, RelayConnectFailureKind, StopReason},
    exchange::exchange,
    exchange_state::{ExchangeCompletion, ExchangeFailure, InfoFailure, InfoFailureKind},
    info::collect_info,
    model::{BootstrapExchange, RelayTransportReceipt},
    session::{NwcRelaySession, ObservationClock, RelaySocket, receipt},
    tls,
    wire::wait,
};
use crate::{
    DecryptedResponse, InfoEvent, PreparedRequest, authorize_read_only, prepare_get_info,
    read_info_event, read_response,
};
use clams_source::nwc::{MAX_RELAY_HANDSHAKE_BYTES, RelayCallFailureKind, RelayEndpoint};
use std::time::Duration;
use tokio::time::Instant;
use tokio_tungstenite::{client_async_with_config, tungstenite::protocol::WebSocketConfig};

mod tcp;

#[doc = r" Establishes one bounded WSS session and read-only authority."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a redacted typed failure retaining all exact bounded record that"]
#[doc = r" was delivered or prepared before failure."]
pub async fn connect_relay(
    request: RelayConnectRequest<'_>,
) -> Result<NwcRelaySession, RelayConnectFailure> {
    let started = Instant::now();
    if request.validate_time(started).is_err() {
        return Err(connect_failure(RelayConnectFailureKind::InvalidInput));
    }
    let endpoint = request
        .settings
        .relays
        .selected(request.selected)
        .cloned()
        .ok_or_else(|| connect_failure(RelayConnectFailureKind::InvalidInput))?;
    let tcp = tcp::connect(&endpoint, &request, started).await?;
    let tls = stopped_connect(
        wait(
            request.deadline,
            request.cancel,
            tls::connect(tcp, endpoint.host(), &request.settings.trust),
        )
        .await,
        RelayConnectFailureKind::Tls,
    )?;
    let budgeted = BudgetedIo::new(tls, MAX_RELAY_HANDSHAKE_BYTES, MAX_RELAY_HANDSHAKE_BYTES);
    let websocket = client_async_with_config(endpoint.as_str(), budgeted, Some(websocket_config()));
    let (socket, _) = stopped_connect(
        Box::pin(wait(request.deadline, request.cancel, websocket)).await,
        RelayConnectFailureKind::WebSocket,
    )?;
    establish_session(request, started, endpoint, socket).await
}

async fn establish_session(
    request: RelayConnectRequest<'_>,
    started: Instant,
    endpoint: RelayEndpoint,
    mut socket: RelaySocket,
) -> Result<NwcRelaySession, RelayConnectFailure> {
    let clock = ObservationClock::new(request.now_unix, started);
    let candidates = collect_info(
        &mut socket,
        request.settings.config.service_pubkey(),
        request.deadline,
        request.cancel,
        |raw| read_info_event(&request.settings.config, raw, clock.now()),
    )
    .await
    .map_err(map_info_failure)?;
    let Some((selected, selected_info)) = select_info(&candidates) else {
        return Err(connect_failure_with(
            RelayConnectFailureKind::MissingInfo,
            candidates,
            None,
            None,
            None,
            None,
            None,
        ));
    };
    let Ok(prepared) = prepare_get_info(
        request.credential,
        &request.settings.config,
        selected_info,
        clock.now(),
        request.settings.request_ttl,
    ) else {
        return Err(connect_failure_with(
            RelayConnectFailureKind::Authority,
            candidates,
            Some(selected),
            None,
            None,
            None,
            None,
        ));
    };
    let selected_info = selected_info.copy_for_bootstrap();
    complete_bootstrap(
        request,
        clock,
        endpoint,
        socket,
        candidates,
        (selected, selected_info),
        prepared,
    )
    .await
}

async fn complete_bootstrap(
    request: RelayConnectRequest<'_>,
    clock: ObservationClock,
    endpoint: RelayEndpoint,
    mut socket: RelaySocket,
    candidates: Vec<InfoEvent>,
    selected: (usize, InfoEvent),
    prepared: PreparedRequest,
) -> Result<NwcRelaySession, RelayConnectFailure> {
    let (selected, selected_info) = selected;
    let exchanged = bootstrap_exchange(&request, clock, &mut socket, &prepared).await;
    let completion = match exchanged {
        Ok(completion) => completion,
        Err(failure) => {
            return Err(connect_failure_with(
                map_call_kind(failure.kind),
                candidates,
                Some(selected),
                Some(prepared),
                None,
                failure.rejected,
                None,
            )
            .caused_by(failure.cause));
        }
    };
    let receipt = receipt(&socket, &completion);
    let Ok(authorization) = authorize_read_only(
        &request.settings.config,
        &selected_info,
        &completion.response,
        request.settings.authorization_ttl,
    ) else {
        return Err(completed_failure(
            RelayConnectFailureKind::Authority,
            candidates,
            selected,
            prepared,
            completion.response,
            receipt,
        ));
    };
    if !completion.reusable {
        return Err(completed_failure(
            RelayConnectFailureKind::CompletedUnusable,
            candidates,
            selected,
            prepared,
            completion.response,
            receipt,
        ));
    }
    let monotonic_deadline = clock
        .started()
        .checked_add(Duration::from_secs(
            request.settings.authorization_ttl.seconds(),
        ))
        .ok_or_else(|| connect_failure(RelayConnectFailureKind::InvalidInput))?;
    if Instant::now() >= monotonic_deadline {
        return Err(completed_failure(
            RelayConnectFailureKind::CompletedUnusable,
            candidates,
            selected,
            prepared,
            completion.response,
            receipt,
        ));
    }
    Ok(NwcRelaySession {
        endpoint,
        socket,
        bootstrap: BootstrapExchange {
            candidates,
            selected,
            selected_info,
            prepared,
            response: completion.response,
            authorization,
            receipt,
        },
        request_ttl: request.settings.request_ttl,
        source_limits: request.settings.source_limits,
        clock,
        monotonic_deadline,
        calls: 1,
        pending_generation: None,
        poisoned: false,
    })
}

async fn bootstrap_exchange(
    request: &RelayConnectRequest<'_>,
    clock: ObservationClock,
    socket: &mut RelaySocket,
    prepared: &PreparedRequest,
) -> Result<ExchangeCompletion, ExchangeFailure> {
    exchange(
        socket,
        prepared,
        request.credential.client_pubkey(),
        request.deadline,
        request.cancel,
        |raw| {
            read_response(
                request.credential,
                prepared,
                raw,
                clock.now(),
                request.settings.source_limits,
            )
        },
    )
    .await
}

fn completed_failure(
    kind: RelayConnectFailureKind,
    candidates: Vec<InfoEvent>,
    selected: usize,
    prepared: PreparedRequest,
    response: DecryptedResponse,
    receipt: RelayTransportReceipt,
) -> RelayConnectFailure {
    connect_failure_with(
        kind,
        candidates,
        Some(selected),
        Some(prepared),
        Some(response),
        None,
        Some(receipt),
    )
}

pub(crate) fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(4096)
        .write_buffer_size(0)
        .max_write_buffer_size(256 * 1024)
        .max_message_size(Some(MAX_WEBSOCKET_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_WEBSOCKET_MESSAGE_BYTES))
}

pub(crate) fn select_info(candidates: &[InfoEvent]) -> Option<(usize, &InfoEvent)> {
    candidates
        .iter()
        .enumerate()
        .max_by(|(_, left), (_, right)| {
            left.event()
                .created_at()
                .cmp(&right.event().created_at())
                .then_with(|| right.event().event_id().cmp(&left.event().event_id()))
        })
}

fn stopped_connect<T, E: std::error::Error + Send + Sync + 'static>(
    result: Result<Result<T, E>, StopReason>,
    operational: RelayConnectFailureKind,
) -> Result<T, RelayConnectFailure> {
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(connect_failure(operational).caused_by(Some(Box::new(error)))),
        Err(StopReason::Deadline) => Err(connect_failure(RelayConnectFailureKind::Deadline)),
        Err(StopReason::Canceled) => Err(connect_failure(RelayConnectFailureKind::Canceled)),
    }
}

fn map_info_failure(failure: InfoFailure) -> RelayConnectFailure {
    let kind = match failure.kind {
        InfoFailureKind::Stopped(StopReason::Deadline) => RelayConnectFailureKind::Deadline,
        InfoFailureKind::Stopped(StopReason::Canceled) => RelayConnectFailureKind::Canceled,
        InfoFailureKind::Protocol => RelayConnectFailureKind::Protocol,
        InfoFailureKind::AuthenticationUnsupported => {
            RelayConnectFailureKind::AuthenticationUnsupported
        }
        InfoFailureKind::Rejected => RelayConnectFailureKind::EventRejected,
    };
    connect_failure_with(
        kind,
        failure.candidates,
        None,
        None,
        None,
        failure.rejected,
        None,
    )
    .caused_by(failure.cause)
}

const fn map_call_kind(kind: RelayCallFailureKind) -> RelayConnectFailureKind {
    match kind {
        RelayCallFailureKind::AuthenticationUnsupported => {
            RelayConnectFailureKind::AuthenticationUnsupported
        }
        RelayCallFailureKind::EventRejected => RelayConnectFailureKind::EventRejected,
        RelayCallFailureKind::Preparation => RelayConnectFailureKind::Authority,
        RelayCallFailureKind::Indeterminate
        | RelayCallFailureKind::BeforePublication
        | RelayCallFailureKind::RelayRejected
        | RelayCallFailureKind::Protocol
        | RelayCallFailureKind::SessionUnavailable
        | RelayCallFailureKind::InvalidInput => RelayConnectFailureKind::Protocol,
    }
}

fn connect_failure(kind: RelayConnectFailureKind) -> RelayConnectFailure {
    connect_failure_with(kind, Vec::new(), None, None, None, None, None)
}

fn connect_failure_with(
    kind: RelayConnectFailureKind,
    candidates: Vec<InfoEvent>,
    selected: Option<usize>,
    prepared: Option<PreparedRequest>,
    response: Option<DecryptedResponse>,
    rejected: Option<clams_source::nwc::RejectedEvent>,
    receipt: Option<RelayTransportReceipt>,
) -> RelayConnectFailure {
    RelayConnectFailure {
        kind,
        candidates,
        selected,
        prepared: prepared.map(Box::new),
        response: response.map(Box::new),
        receipt,
        rejected: rejected.map(Box::new),
        cause: None,
    }
}

