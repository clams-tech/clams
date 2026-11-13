#![doc = r" Bounded parsing of relay-delivered Nostr Wallet Connect events. Signatures are trusted as delivered."]

mod fields;
mod received;
mod record;
mod rejection;

pub use fields::{validate_info_fields, validate_response_fields};
pub use received::{ReceivedEvent, parse_event};
pub use record::EventRecord;
pub use rejection::{RejectedEvent, Rejection, RejectionReason};
