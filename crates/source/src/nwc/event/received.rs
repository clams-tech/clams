#![doc = "Received NWC event and its rejection."]
use super::{EventRecord, RejectedEvent, Rejection, RejectionReason};
use crate::nwc::limits::{MAX_TAG_ELEMENT_BYTES, MAX_TAG_ELEMENTS};
use crate::nwc::{MAX_EVENT_TAGS, MAX_SIGNED_EVENT_BYTES};
use nostr::event::Event;
use serde::Deserialize;

#[doc = r" A relay-delivered event whose shape and bounds were checked. The ID and signature are trusted as delivered."]
pub struct ReceivedEvent {
    #[doc = r" Native event as delivered."]
    pub event: Event,
    raw: Vec<u8>,
}

impl ReceivedEvent {
    #[doc = r" Rejects the event while retaining its exact bytes."]
    #[must_use]
    pub fn reject(self, rejection: impl Into<Rejection>) -> RejectedEvent {
        RejectedEvent::new(rejection, Some(self.raw))
    }

    #[doc = r" Converts the event into its archived record."]
    #[must_use]
    pub fn into_record(self) -> EventRecord {
        EventRecord::from_event(self.raw, &self.event)
    }
}

#[doc = r" Parses one bounded event without checking its NWC role or signature."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a redacted failure and retains the exact rejected bytes whenever they"]
#[doc = r" fit the signed-event byte bound."]
pub fn parse_event(raw_event: &[u8]) -> Result<ReceivedEvent, RejectedEvent> {
    if raw_event.len() > MAX_SIGNED_EVENT_BYTES {
        return Err(RejectedEvent::new(RejectionReason::EventTooLarge, None));
    }
    let event_bytes = raw_event.to_vec();
    let event = match serde_json::from_slice::<StrictEventShape>(&event_bytes)
        .and_then(|_| serde_json::from_slice::<Event>(&event_bytes))
    {
        Ok(event) => event,
        Err(error) => {
            return Err(RejectedEvent::new(
                Rejection::caused_by(RejectionReason::InvalidEvent)(error),
                Some(event_bytes),
            ));
        }
    };
    let received = ReceivedEvent {
        event,
        raw: event_bytes,
    };
    if !structure_is_bounded(&received.event) {
        return Err(received.reject(RejectionReason::EventStructureTooLarge));
    }
    Ok(received)
}

fn structure_is_bounded(event: &Event) -> bool {
    event.tags.len() <= MAX_EVENT_TAGS
        && event.tags.iter().all(|tag| {
            tag.as_slice().len() <= MAX_TAG_ELEMENTS
                && tag
                    .as_slice()
                    .iter()
                    .all(|element| element.len() <= MAX_TAG_ELEMENT_BYTES)
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictEventShape {
    #[serde(rename = "id")]
    _id: serde::de::IgnoredAny,
    #[serde(rename = "pubkey")]
    _pubkey: serde::de::IgnoredAny,
    #[serde(rename = "created_at")]
    _created_at: serde::de::IgnoredAny,
    #[serde(rename = "kind")]
    _kind: serde::de::IgnoredAny,
    #[serde(rename = "tags")]
    _tags: serde::de::IgnoredAny,
    #[serde(rename = "content")]
    _content: serde::de::IgnoredAny,
    #[serde(rename = "sig")]
    _sig: serde::de::IgnoredAny,
}
