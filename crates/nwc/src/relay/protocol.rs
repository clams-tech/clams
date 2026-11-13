#![doc = r" Parsing of relay protocol messages within exposure bounds."]
use crate::PreparedRequest;
use nostr::{
    event::{Event, EventId, Kind},
    filter::Filter,
    key::PublicKey,
    message::{ClientMessage, RelayMessage, SubscriptionId},
};
use serde_json::value::RawValue;
use std::error::Error;

pub(crate) const MAX_EXPOSED_MESSAGES: u8 = 32;
pub(crate) const MAX_INFO_CANDIDATES: usize = 8;

pub(crate) struct ParsedRelayMessage {
    pub(crate) message: RelayMessage<'static>,
    pub(crate) raw_event: Option<Vec<u8>>,
}

#[derive(Debug, thiserror::Error)]
#[error("malformed NWC relay message")]
pub(crate) struct RelayParseFailure {
    pub(crate) event_subscription: Option<String>,
    pub(crate) raw_event: Option<Vec<u8>>,
    #[source]
    pub(crate) cause: Option<Box<dyn Error + Send + Sync>>,
}

impl RelayParseFailure {
    fn without_event(cause: Option<Box<dyn Error + Send + Sync>>) -> Self {
        Self {
            event_subscription: None,
            raw_event: None,
            cause,
        }
    }

    fn caused_by(mut self, cause: impl Error + Send + Sync + 'static) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }
}

pub(crate) fn parse_relay_message(text: &str) -> Result<ParsedRelayMessage, RelayParseFailure> {
    let elements: Vec<Box<RawValue>> = serde_json::from_str(text)
        .map_err(|error| RelayParseFailure::without_event(Some(Box::new(error))))?;
    let message = RelayMessage::from_json(text)
        .map_err(|error| event_parse_failure(&elements).caused_by(error))?;
    if elements.len() != expected_elements(&message) {
        return Err(event_parse_failure(&elements));
    }
    let raw_event = if matches!(message, RelayMessage::Event { .. }) {
        elements.get(2).map(|raw| raw.get().as_bytes().to_vec())
    } else {
        None
    };
    if matches!(message, RelayMessage::Event { .. }) && raw_event.is_none() {
        return Err(event_parse_failure(&elements));
    }
    Ok(ParsedRelayMessage { message, raw_event })
}

fn event_parse_failure(elements: &[Box<RawValue>]) -> RelayParseFailure {
    let [kind, subscription, event] = elements else {
        return RelayParseFailure::without_event(None);
    };
    if !matches!(serde_json::from_str::<&str>(kind.get()), Ok("EVENT")) {
        return RelayParseFailure::without_event(None);
    }
    let raw_event = Some(event.get().as_bytes().to_vec());
    match serde_json::from_str(subscription.get()) {
        Ok(event_subscription) => RelayParseFailure {
            event_subscription,
            raw_event,
            cause: None,
        },
        Err(error) => RelayParseFailure {
            event_subscription: None,
            raw_event,
            cause: Some(Box::new(error)),
        },
    }
}

pub(crate) fn info_subscription() -> (SubscriptionId, String) {
    let subscription = SubscriptionId::generate();
    (subscription.clone(), subscription.as_str().to_owned())
}

pub(crate) fn info_request(service_key: [u8; 32], subscription: SubscriptionId) -> String {
    let filter = Filter::new()
        .author(PublicKey::from_byte_array(service_key))
        .kind(Kind::WalletConnectInfo)
        .limit(MAX_INFO_CANDIDATES);
    ClientMessage::req(subscription, filter).as_json()
}

pub(crate) fn response_subscription(
    service_key: [u8; 32],
    client_key: [u8; 32],
    request_id: [u8; 32],
) -> (SubscriptionId, String) {
    let subscription = SubscriptionId::generate();
    let filter = Filter::new()
        .author(PublicKey::from_byte_array(service_key))
        .kind(Kind::WalletConnectResponse)
        .pubkey(PublicKey::from_byte_array(client_key))
        .event(EventId::from_byte_array(request_id));
    let request = ClientMessage::req(subscription.clone(), filter).as_json();
    (subscription, request)
}

pub(crate) fn publication(prepared: &PreparedRequest) -> Result<String, nostr::error::Error> {
    Ok(ClientMessage::event(Event::from_json(prepared.event().raw_event())?).as_json())
}

pub(crate) fn close(subscription: SubscriptionId) -> String {
    ClientMessage::close(subscription).as_json()
}

const fn expected_elements(message: &RelayMessage<'_>) -> usize {
    match message {
        RelayMessage::Event { .. }
        | RelayMessage::Closed { .. }
        | RelayMessage::Count { .. }
        | RelayMessage::NegMsg { .. }
        | RelayMessage::NegErr { .. } => 3,
        RelayMessage::Ok { .. } => 4,
        RelayMessage::EndOfStoredEvents(_)
        | RelayMessage::Notice(_)
        | RelayMessage::Auth { .. } => 2,
    }
}
