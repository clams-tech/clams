#![doc = "Reads bounded Commando fragments and the Lightning messages allowed between them."]

use super::{CommandoError, MAX_COMMANDO_FRAGMENT_BYTES, MAX_COMMANDO_FRAGMENTS};
use lightning::ln::msgs::{ChannelAnnouncement, ChannelUpdate, NodeAnnouncement};
use lightning::util::ser::LengthReadable;
use lnsocket::{
    LNSocket,
    commando::{IncomingCommandoMessage, read_incoming_commando_message},
    ln::{
        msgs::{DecodeError, Pong},
        wire::Message,
    },
};

const MAX_COMMANDO_GOSSIP_MESSAGES: usize = 256;

#[derive(Debug)]
enum IncomingMessage {
    Commando(IncomingCommandoMessage),
    Gossip,
}

pub(super) async fn read(
    socket: &mut LNSocket,
    request_id: u64,
    max_response_bytes: usize,
) -> Result<Vec<u8>, CommandoError> {
    let mut body = Vec::new();
    let mut fragments = 0usize;
    let mut gossip_messages = 0usize;
    loop {
        let message = socket
            .read_custom(read_incoming_message)
            .await
            .or(Err(CommandoError::Transport))?;
        match message {
            Message::Ping(ping) => {
                socket
                    .write(&Pong {
                        byteslen: ping.ponglen,
                    })
                    .await
                    .or(Err(CommandoError::Transport))?;
            }
            Message::Custom(IncomingMessage::Commando(IncomingCommandoMessage::Chunk(chunk))) => {
                append_fragment(
                    &mut body,
                    chunk.req_id,
                    &chunk.chunk,
                    request_id,
                    max_response_bytes,
                    &mut fragments,
                )?;
            }
            Message::Custom(IncomingMessage::Commando(IncomingCommandoMessage::Done(chunk))) => {
                append_fragment(
                    &mut body,
                    chunk.req_id,
                    &chunk.chunk,
                    request_id,
                    max_response_bytes,
                    &mut fragments,
                )?;
                if body.is_empty() {
                    return Err(CommandoError::InvalidResponse);
                }
                return Ok(body);
            }
            Message::Custom(IncomingMessage::Gossip) => {
                gossip_messages = gossip_messages
                    .checked_add(1)
                    .ok_or(CommandoError::TooManyGossipMessages)?;
                if gossip_messages > MAX_COMMANDO_GOSSIP_MESSAGES {
                    return Err(CommandoError::TooManyGossipMessages);
                }
            }
            Message::Init(_)
            | Message::Error(_)
            | Message::Warning(_)
            | Message::Pong(_)
            | Message::Unknown(_) => return Err(CommandoError::InvalidResponse),
        }
    }
}

fn read_incoming_message(
    message_type: u16,
    payload: &mut std::io::Cursor<&[u8]>,
) -> Result<Option<IncomingMessage>, DecodeError> {
    match message_type {
        256 => {
            read_gossip::<ChannelAnnouncement>(payload)?;
            Ok(Some(IncomingMessage::Gossip))
        }
        257 => {
            read_gossip::<NodeAnnouncement>(payload)?;
            Ok(Some(IncomingMessage::Gossip))
        }
        258 => {
            read_gossip::<ChannelUpdate>(payload)?;
            Ok(Some(IncomingMessage::Gossip))
        }
        _ => read_incoming_commando_message(message_type, payload)
            .map(|message| message.map(IncomingMessage::Commando)),
    }
}

fn read_gossip<T: LengthReadable>(payload: &mut std::io::Cursor<&[u8]>) -> Result<(), DecodeError> {
    let start = usize::try_from(payload.position()).or(Err(DecodeError::ShortRead))?;
    let bytes = payload
        .get_ref()
        .get(start..)
        .ok_or(DecodeError::ShortRead)?;
    let mut remaining = bytes;
    let message =
        T::read_from_fixed_length_buffer(&mut remaining).or(Err(DecodeError::InvalidValue))?;
    if !remaining.is_empty() {
        return Err(DecodeError::InvalidValue);
    }
    let consumed = bytes
        .len()
        .checked_sub(remaining.len())
        .ok_or(DecodeError::ShortRead)?;
    let consumed = u64::try_from(consumed).or(Err(DecodeError::ShortRead))?;
    let next_position = payload
        .position()
        .checked_add(consumed)
        .ok_or(DecodeError::ShortRead)?;
    drop(message);
    payload.set_position(next_position);
    Ok(())
}

fn append_fragment(
    body: &mut Vec<u8>,
    actual_request_id: u64,
    fragment: &[u8],
    expected_request_id: u64,
    max_response_bytes: usize,
    fragments: &mut usize,
) -> Result<(), CommandoError> {
    *fragments = fragments
        .checked_add(1)
        .ok_or(CommandoError::TooManyFragments)?;
    if *fragments > MAX_COMMANDO_FRAGMENTS {
        return Err(CommandoError::TooManyFragments);
    }
    if actual_request_id != expected_request_id {
        return Err(CommandoError::InvalidResponse);
    }
    if fragment.len() > MAX_COMMANDO_FRAGMENT_BYTES {
        return Err(CommandoError::FragmentTooLarge);
    }
    let next_len = body
        .len()
        .checked_add(fragment.len())
        .ok_or(CommandoError::ResponseTooLarge)?;
    if next_len > max_response_bytes {
        return Err(CommandoError::ResponseTooLarge);
    }
    body.extend_from_slice(fragment);
    Ok(())
}
