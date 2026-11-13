#![doc = "Retained NWC event record."]
use nostr::event::Event;
use std::fmt;

#[doc = r" Exact bounded Nostr event plus its outer metadata as delivered."]
#[derive(Clone)]
pub struct EventRecord {
    raw_event: Vec<u8>,
    event_id: [u8; 32],
    author: [u8; 32],
    created_at: u64,
    kind: u16,
}

impl EventRecord {
    #[doc = r" Records the outer metadata of an event as delivered by the relay or produced locally."]
    #[must_use]
    pub fn from_event(raw_event: Vec<u8>, event: &Event) -> Self {
        Self {
            raw_event,
            event_id: event.id.to_bytes(),
            author: event.pubkey.to_bytes(),
            created_at: event.created_at.as_secs(),
            kind: event.kind.as_u16(),
        }
    }

    #[doc = r" Exact signed-event JSON supplied to or emitted by this boundary."]
    #[must_use]
    pub fn raw_event(&self) -> &[u8] {
        &self.raw_event
    }

    #[doc = r" NIP-01 event identifier."]
    #[must_use]
    pub const fn event_id(&self) -> [u8; 32] {
        self.event_id
    }

    #[doc = r" Event author public key."]
    #[must_use]
    pub const fn author(&self) -> [u8; 32] {
        self.author
    }

    #[doc = r" Signed event creation second. This is provenance, not receipt time."]
    #[must_use]
    pub const fn created_at(&self) -> u64 {
        self.created_at
    }

    #[doc = r" Signed Nostr event kind."]
    #[must_use]
    pub const fn kind(&self) -> u16 {
        self.kind
    }
}

impl fmt::Debug for EventRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EventRecord")
            .field("created_at", &self.created_at)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
