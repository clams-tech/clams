#![doc = r" Publish-and-await exchange of one NWC request and its response over a relay."]
use super::{
    budget::BudgetedIo,
    error::RelayProtocolFailure,
    exchange_state::{
        Acknowledgement, CloseStatus, ExchangeCompletion, ExchangeFailure,
        before_publication_caused, before_publication_protocol, completed, indeterminate_caused,
        indeterminate_transport, protocol_failure,
    },
    protocol::{
        ParsedRelayMessage, close, parse_relay_message, publication, response_subscription,
    },
    wire::{ReceiveFailure, begin_epoch, next_message, wait},
};
use crate::{DecryptedResponse, PreparedRequest};
use clams_source::nwc::RejectedEvent;
use futures_util::SinkExt;
use nostr::message::RelayMessage;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};
use tokio_util::sync::CancellationToken;

pub(crate) async fn exchange<S, F>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    prepared: &PreparedRequest,
    client_key: [u8; 32],
    deadline: Instant,
    cancel: &CancellationToken,
    mut read_event: F,
) -> Result<ExchangeCompletion, ExchangeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(&[u8]) -> Result<DecryptedResponse, RejectedEvent>,
{
    begin_epoch(socket).map_err(before_publication_caused)?;
    let request_id = prepared.event().event_id();
    let (subscription, subscribe) =
        response_subscription(prepared.service_pubkey(), client_key, request_id);
    wait(
        deadline,
        cancel,
        socket.send(Message::Text(subscribe.into())),
    )
    .await
    .map_err(before_publication_caused)?
    .map_err(before_publication_caused)?;
    let mut messages = 0_u8;
    wait_for_eose(
        socket,
        subscription.as_str(),
        deadline,
        cancel,
        &mut messages,
    )
    .await?;

    let publication = publication(prepared).map_err(before_publication_caused)?;
    wait(
        deadline,
        cancel,
        socket.send(Message::Text(publication.into())),
    )
    .await
    .map_err(indeterminate_caused)?
    .map_err(indeterminate_caused)?;

    receive_response(
        socket,
        subscription,
        request_id,
        deadline,
        cancel,
        &mut messages,
        &mut read_event,
    )
    .await
}

async fn wait_for_eose<S>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    subscription: &str,
    deadline: Instant,
    cancel: &CancellationToken,
    messages: &mut u8,
) -> Result<(), ExchangeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    loop {
        let message = next_message(socket, deadline, cancel, messages)
            .await
            .map_err(before_publication_caused)?;
        let Message::Text(text) = message else {
            if matches!(message, Message::Ping(_) | Message::Pong(_)) {
                continue;
            }
            return Err(before_publication_protocol());
        };
        let parsed = parse_relay_message(&text).map_err(before_publication_caused)?;
        match parsed.message {
            RelayMessage::EndOfStoredEvents(received) if received.as_str() == subscription => {
                return Ok(());
            }
            RelayMessage::Auth { .. } => {
                return Err(before_publication_protocol());
            }
            RelayMessage::Event { .. }
            | RelayMessage::Closed { .. }
            | RelayMessage::Count { .. }
            | RelayMessage::NegMsg { .. }
            | RelayMessage::NegErr { .. }
            | RelayMessage::Ok { .. }
            | RelayMessage::EndOfStoredEvents(_)
            | RelayMessage::Notice(_) => return Err(before_publication_protocol()),
        }
    }
}

async fn receive_response<S, F>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    subscription: nostr::message::SubscriptionId,
    request_id: [u8; 32],
    deadline: Instant,
    cancel: &CancellationToken,
    messages: &mut u8,
    read_event: &mut F,
) -> Result<ExchangeCompletion, ExchangeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnMut(&[u8]) -> Result<DecryptedResponse, RejectedEvent>,
{
    let mut acknowledgement = Acknowledgement::Missing;
    let mut response = None;
    loop {
        if response.is_some() && acknowledgement != Acknowledgement::Missing {
            let response = response.ok_or_else(indeterminate_transport)?;
            return finish_response(
                socket,
                subscription,
                deadline,
                cancel,
                response,
                acknowledgement,
            )
            .await;
        }
        let received = next_message(socket, deadline, cancel, messages).await;
        let message = match received {
            Ok(message) => message,
            Err(failure) => return stopped_receive(failure, response.take(), acknowledgement),
        };
        match classify_response(
            message,
            &subscription,
            request_id,
            response.is_some(),
            acknowledgement,
            read_event,
        )? {
            ResponseMessage::Ignore => {}
            ResponseMessage::Acknowledgement(received) => acknowledgement = received,
            ResponseMessage::Response(received) => response = Some(*received),
            ResponseMessage::Stop => {
                let Some(response) = response else {
                    return Err(protocol_failure(RelayProtocolFailure::UnexpectedMessage));
                };
                return Ok(completed(
                    response,
                    acknowledgement,
                    CloseStatus::NotSent,
                    false,
                ));
            }
        }
    }
}

fn classify_response<F>(
    message: Message,
    subscription: &nostr::message::SubscriptionId,
    request_id: [u8; 32],
    has_response: bool,
    acknowledgement: Acknowledgement,
    read_event: &mut F,
) -> Result<ResponseMessage, ExchangeFailure>
where
    F: FnMut(&[u8]) -> Result<DecryptedResponse, RejectedEvent>,
{
    let Message::Text(text) = message else {
        return if matches!(message, Message::Ping(_) | Message::Pong(_)) {
            Ok(ResponseMessage::Ignore)
        } else if has_response {
            Ok(ResponseMessage::Stop)
        } else {
            Err(protocol_failure(RelayProtocolFailure::UnexpectedMessage))
        };
    };
    let parsed = match parse_relay_message(&text) {
        Ok(parsed) => parsed,
        Err(failure)
            if !has_response
                && failure.event_subscription.as_deref() == Some(subscription.as_str()) =>
        {
            let Some(event_bytes) = failure.raw_event else {
                return Err(protocol_failure(RelayProtocolFailure::UnexpectedMessage));
            };
            return match read_event(&event_bytes) {
                Ok(_) => Err(protocol_failure(RelayProtocolFailure::UnexpectedMessage)),
                Err(rejected) => Err(ExchangeFailure::event_rejected(rejected)),
            };
        }
        Err(failure) => {
            return if has_response {
                Ok(ResponseMessage::Stop)
            } else {
                Err(protocol_failure(failure))
            };
        }
    };
    classify_relay_message(
        parsed,
        subscription,
        request_id,
        has_response,
        acknowledgement,
        read_event,
    )
}

fn classify_relay_message<F>(
    parsed: ParsedRelayMessage,
    subscription: &nostr::message::SubscriptionId,
    request_id: [u8; 32],
    has_response: bool,
    acknowledgement: Acknowledgement,
    read_event: &mut F,
) -> Result<ResponseMessage, ExchangeFailure>
where
    F: FnMut(&[u8]) -> Result<DecryptedResponse, RejectedEvent>,
{
    match parsed.message {
        RelayMessage::Ok {
            event_id, status, ..
        } if event_id.to_bytes() == request_id && acknowledgement == Acknowledgement::Missing => {
            Ok(ResponseMessage::Acknowledgement(if status {
                Acknowledgement::Accepted
            } else {
                Acknowledgement::Rejected
            }))
        }
        RelayMessage::Event {
            subscription_id, ..
        } if subscription_id.as_str() == subscription.as_str() && !has_response => {
            let event_bytes = parsed
                .raw_event
                .ok_or_else(|| protocol_failure(RelayProtocolFailure::UnexpectedMessage))?;
            read_event(&event_bytes)
                .map(Box::new)
                .map(ResponseMessage::Response)
                .map_err(ExchangeFailure::event_rejected)
        }
        RelayMessage::Auth { .. } => {
            if has_response {
                Ok(ResponseMessage::Stop)
            } else {
                Err(ExchangeFailure::unsupported_authentication())
            }
        }
        RelayMessage::Event { .. }
        | RelayMessage::Ok { .. }
        | RelayMessage::Closed { .. }
        | RelayMessage::Count { .. }
        | RelayMessage::NegMsg { .. }
        | RelayMessage::NegErr { .. }
        | RelayMessage::EndOfStoredEvents(_)
        | RelayMessage::Notice(_)
            if has_response =>
        {
            Ok(ResponseMessage::Stop)
        }
        RelayMessage::Event { .. } | RelayMessage::Ok { .. } => {
            Err(protocol_failure(RelayProtocolFailure::UnexpectedMessage))
        }
        RelayMessage::Closed { .. }
        | RelayMessage::Count { .. }
        | RelayMessage::NegMsg { .. }
        | RelayMessage::NegErr { .. }
        | RelayMessage::EndOfStoredEvents(_)
        | RelayMessage::Notice(_) => Err(protocol_failure(RelayProtocolFailure::UnexpectedMessage)),
    }
}

async fn finish_response<S>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    subscription: nostr::message::SubscriptionId,
    deadline: Instant,
    cancel: &CancellationToken,
    response: DecryptedResponse,
    acknowledgement: Acknowledgement,
) -> Result<ExchangeCompletion, ExchangeFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let close_message = close(subscription);
    let close_result = wait(
        deadline,
        cancel,
        socket.send(Message::Text(close_message.into())),
    )
    .await;
    match close_result {
        Ok(Ok(())) => Ok(completed(
            response,
            acknowledgement,
            CloseStatus::Sent,
            acknowledgement == Acknowledgement::Accepted,
        )),
        _ => Ok(completed(
            response,
            acknowledgement,
            CloseStatus::Failed,
            false,
        )),
    }
}

fn stopped_receive(
    failure: ReceiveFailure,
    response: Option<DecryptedResponse>,
    acknowledgement: Acknowledgement,
) -> Result<ExchangeCompletion, ExchangeFailure> {
    if let Some(response) = response {
        return Ok(completed(
            response,
            acknowledgement,
            CloseStatus::NotSent,
            false,
        ));
    }
    match failure {
        ReceiveFailure::Stopped(reason) if acknowledgement == Acknowledgement::Rejected => {
            Err(ExchangeFailure::rejected(reason))
        }
        failure @ (ReceiveFailure::Stopped(_)
        | ReceiveFailure::Protocol(_)
        | ReceiveFailure::Transport(_)) => Err(indeterminate_caused(failure)),
    }
}

enum ResponseMessage {
    Ignore,
    Acknowledgement(Acknowledgement),
    Response(Box<DecryptedResponse>),
    Stop,
}
