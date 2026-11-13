#![doc = r" WebSocket epoch start and receive failure handling."]
use super::{
    budget::BudgetedIo,
    error::{RelayProtocolFailure, StopReason},
    protocol::MAX_EXPOSED_MESSAGES,
};
use clams_source::nwc::{MAX_EXCHANGE_READ_BYTES, MAX_EXCHANGE_WRITE_BYTES};
use futures_util::StreamExt;
use std::{future::Future, io};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::{Instant, timeout_at},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Error as WsError, Message},
};
use tokio_util::sync::CancellationToken;

pub(crate) fn begin_epoch<S>(socket: &mut WebSocketStream<BudgetedIo<S>>) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    socket
        .get_mut()
        .begin_epoch(MAX_EXCHANGE_READ_BYTES, MAX_EXCHANGE_WRITE_BYTES)
}

pub(crate) async fn next_message<S>(
    socket: &mut WebSocketStream<BudgetedIo<S>>,
    deadline: Instant,
    cancel: &CancellationToken,
    messages: &mut u8,
) -> Result<Message, ReceiveFailure>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if *messages == MAX_EXPOSED_MESSAGES {
        return Err(ReceiveFailure::Protocol(RelayProtocolFailure::MessageLimit));
    }
    let next = wait(deadline, cancel, socket.next())
        .await
        .map_err(ReceiveFailure::Stopped)?;
    let message = next
        .ok_or(ReceiveFailure::Protocol(RelayProtocolFailure::Transport))?
        .map_err(ReceiveFailure::Transport)?;
    *messages = messages
        .checked_add(1)
        .ok_or(ReceiveFailure::Protocol(RelayProtocolFailure::MessageLimit))?;
    Ok(message)
}

pub(crate) async fn wait<F: Future>(
    deadline: Instant,
    cancel: &CancellationToken,
    future: F,
) -> Result<F::Output, StopReason> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(StopReason::Canceled),
        result = timeout_at(deadline, future) => result.map_err(StopReason::from),
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ReceiveFailure {
    #[error(transparent)]
    Stopped(StopReason),
    #[error(transparent)]
    Protocol(RelayProtocolFailure),
    #[error("NWC relay WebSocket receive failed")]
    Transport(#[source] WsError),
}
