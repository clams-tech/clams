#![doc = r" Collection and classification of relay info event messages."]
use super::{
    budget::BudgetedIo,
    exchange_state::{InfoFailure, InfoFailureKind, info_failure, info_receive_failure},
    protocol::{
        MAX_INFO_CANDIDATES, RelayParseFailure, close, info_request, info_subscription,
        parse_relay_message,
    },
    wire::{begin_epoch, next_message, wait},
};
use crate::InfoEvent;
use clams_source::nwc::RejectedEvent;
use futures_util::SinkExt;
use nostr::message::{RelayMessage, SubscriptionId};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::Instant,
};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};
use tokio_util::sync::CancellationToken;

pub(crate) async fn collect_info<S, F>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    service_key: [u8; 32],
    deadline: Instant,
    cancel: &CancellationToken,
    mut read_event: F,
) -> Result<Vec<InfoEvent>, InfoFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(&[u8]) -> Result<InfoEvent, RejectedEvent>,
{
    if let Err(error) = begin_epoch(socket) {
        return Err(info_failure(InfoFailureKind::Protocol, Vec::new(), None).caused_by(error));
    }
    let (subscription, subscription_text) = info_subscription();
    let request = info_request(service_key, subscription.clone());
    match wait(deadline, cancel, socket.send(Message::Text(request.into()))).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return Err(info_failure(InfoFailureKind::Protocol, Vec::new(), None).caused_by(error));
        }
        Err(reason) => {
            return Err(
                info_failure(InfoFailureKind::Stopped(reason), Vec::new(), None).caused_by(reason),
            );
        }
    }
    receive_info(
        socket,
        subscription,
        &subscription_text,
        deadline,
        cancel,
        &mut read_event,
    )
    .await
}

async fn receive_info<S, F>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    subscription: SubscriptionId,
    subscription_text: &str,
    deadline: Instant,
    cancel: &CancellationToken,
    read_event: &mut F,
) -> Result<Vec<InfoEvent>, InfoFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(&[u8]) -> Result<InfoEvent, RejectedEvent>,
{
    let mut candidates = Vec::new();
    let mut messages = 0_u8;
    loop {
        let message = match next_message(socket, deadline, cancel, &mut messages).await {
            Ok(message) => message,
            Err(failure) => return Err(info_receive_failure(failure, candidates)),
        };
        match classify_info(message, subscription_text, read_event) {
            Ok(InfoMessage::Ignore) => {}
            Ok(InfoMessage::Candidate(candidate)) => {
                if candidates.len() == MAX_INFO_CANDIDATES {
                    return Err(info_failure(InfoFailureKind::Protocol, candidates, None));
                }
                candidates.push(candidate);
            }
            Ok(InfoMessage::Complete) => {
                return finish_info(socket, subscription, deadline, cancel, candidates).await;
            }
            Err(InfoMessageFailure::Protocol) => {
                return Err(info_failure(InfoFailureKind::Protocol, candidates, None));
            }
            Err(InfoMessageFailure::Malformed(failure)) => {
                return Err(
                    info_failure(InfoFailureKind::Protocol, candidates, None).caused_by(failure)
                );
            }
            Err(InfoMessageFailure::Unsupported) => {
                return Err(info_failure(
                    InfoFailureKind::AuthenticationUnsupported,
                    candidates,
                    None,
                ));
            }
            Err(InfoMessageFailure::Rejected(rejected)) => {
                return Err(info_failure(
                    InfoFailureKind::Rejected,
                    candidates,
                    Some(rejected),
                ));
            }
        }
    }
}

fn classify_info<F>(
    message: Message,
    subscription: &str,
    read_event: &mut F,
) -> Result<InfoMessage, InfoMessageFailure>
where
    F: FnMut(&[u8]) -> Result<InfoEvent, RejectedEvent>,
{
    let Message::Text(text) = message else {
        return if matches!(message, Message::Ping(_) | Message::Pong(_)) {
            Ok(InfoMessage::Ignore)
        } else {
            Err(InfoMessageFailure::Protocol)
        };
    };
    let parsed = match parse_relay_message(&text) {
        Ok(parsed) => parsed,
        Err(failure) if failure.event_subscription.as_deref() == Some(subscription) => {
            let Some(event_bytes) = failure.raw_event else {
                return Err(InfoMessageFailure::Protocol);
            };
            return match read_event(&event_bytes) {
                Ok(_) => Err(InfoMessageFailure::Protocol),
                Err(rejected) => Err(InfoMessageFailure::Rejected(rejected)),
            };
        }
        Err(failure) => return Err(InfoMessageFailure::Malformed(failure)),
    };
    match parsed.message {
        RelayMessage::Event {
            subscription_id, ..
        } if subscription_id.as_str() == subscription => {
            let Some(event_bytes) = parsed.raw_event else {
                return Err(InfoMessageFailure::Protocol);
            };
            read_event(&event_bytes)
                .map(InfoMessage::Candidate)
                .map_err(InfoMessageFailure::Rejected)
        }
        RelayMessage::EndOfStoredEvents(received) if received.as_str() == subscription => {
            Ok(InfoMessage::Complete)
        }
        RelayMessage::Auth { .. } => Err(InfoMessageFailure::Unsupported),
        RelayMessage::Event { .. }
        | RelayMessage::EndOfStoredEvents(_)
        | RelayMessage::Closed { .. }
        | RelayMessage::Count { .. }
        | RelayMessage::Ok { .. }
        | RelayMessage::NegMsg { .. }
        | RelayMessage::NegErr { .. }
        | RelayMessage::Notice(_) => Err(InfoMessageFailure::Protocol),
    }
}

async fn finish_info<S>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    subscription: SubscriptionId,
    deadline: Instant,
    cancel: &CancellationToken,
    candidates: Vec<InfoEvent>,
) -> Result<Vec<InfoEvent>, InfoFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let close_message = close(subscription);
    match wait(
        deadline,
        cancel,
        socket.send(Message::Text(close_message.into())),
    )
    .await
    {
        Ok(Ok(())) => Ok(candidates),
        Ok(Err(error)) => {
            Err(info_failure(InfoFailureKind::Protocol, candidates, None).caused_by(error))
        }
        Err(reason) => {
            Err(info_failure(InfoFailureKind::Stopped(reason), candidates, None).caused_by(reason))
        }
    }
}

enum InfoMessage {
    Ignore,
    Candidate(InfoEvent),
    Complete,
}

enum InfoMessageFailure {
    Protocol,
    Malformed(RelayParseFailure),
    Unsupported,
    Rejected(RejectedEvent),
}
