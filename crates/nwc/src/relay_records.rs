#![doc = r" Relay transport receipts: acknowledgement, close status and byte totals."]
use crate::{AuthorizedReadOnlyConnection, DecryptedResponse, InfoEvent, PreparedRequest};
use clams_source::nwc::{RelayAcknowledgement, RelayCloseStatus};
use std::fmt;

#[doc = r" Bounded transport receipt for one decrypted response."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayTransportReceipt {
    pub(crate) acknowledgement: RelayAcknowledgement,
    pub(crate) close: RelayCloseStatus,
    pub(crate) total_read_bytes: u64,
    pub(crate) total_written_bytes: u64,
    pub(crate) reusable_session: bool,
}

impl RelayTransportReceipt {
    #[doc = r" Relay acknowledgement state. Wallet decryption remains authority."]
    #[must_use]
    pub const fn acknowledgement(&self) -> RelayAcknowledgement {
        self.acknowledgement
    }

    #[doc = r" Response-subscription cleanup state."]
    #[must_use]
    pub const fn close_status(&self) -> RelayCloseStatus {
        self.close
    }

    #[doc = r" Cumulative plaintext WebSocket bytes read on this connection."]
    #[must_use]
    pub const fn total_read_bytes(&self) -> u64 {
        self.total_read_bytes
    }

    #[doc = r" Cumulative plaintext WebSocket bytes written on this connection."]
    #[must_use]
    pub const fn total_written_bytes(&self) -> u64 {
        self.total_written_bytes
    }

    #[doc = r" Whether the protocol stream is clean enough for another call."]
    #[must_use]
    pub const fn session_is_reusable(&self) -> bool {
        self.reusable_session
    }
}

#[doc = r" Complete exchange that established read-only authority for a session."]
pub struct BootstrapExchange {
    pub(crate) candidates: Vec<InfoEvent>,
    pub(crate) selected: usize,
    pub(crate) selected_info: InfoEvent,
    pub(crate) prepared: PreparedRequest,
    pub(crate) response: DecryptedResponse,
    pub(crate) authorization: AuthorizedReadOnlyConnection,
    pub(crate) receipt: RelayTransportReceipt,
}

impl BootstrapExchange {
    #[doc = r" All delivered kind-13194 candidates in relay delivery order."]
    #[must_use]
    pub fn info_candidates(&self) -> &[InfoEvent] {
        &self.candidates
    }

    #[doc = r" Index of the NIP-01 replaceable winner in [`Self::info_candidates`]."]
    #[must_use]
    pub const fn selected_info_index(&self) -> usize {
        self.selected
    }

    #[doc = r" Selected delivered kind-13194 record."]
    #[must_use]
    pub fn selected_info(&self) -> &InfoEvent {
        &self.selected_info
    }

    #[doc = r" Exact encrypted and signed bootstrap request."]
    #[must_use]
    pub const fn prepared_get_info(&self) -> &PreparedRequest {
        &self.prepared
    }

    #[doc = r" Exact decrypted bootstrap response."]
    #[must_use]
    pub const fn get_info_response(&self) -> &DecryptedResponse {
        &self.response
    }

    #[doc = r" Exact short-lived read-only authority used by later calls."]
    #[must_use]
    pub const fn authorization(&self) -> &AuthorizedReadOnlyConnection {
        &self.authorization
    }

    #[doc = r" Relay delivery receipt for the bootstrap response."]
    #[must_use]
    pub const fn transport_receipt(&self) -> RelayTransportReceipt {
        self.receipt
    }
}

impl fmt::Debug for BootstrapExchange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BootstrapExchange")
            .field("info_candidates", &self.candidates.len())
            .field("selected", &self.selected)
            .field("receipt", &self.receipt)
            .finish_non_exhaustive()
    }
}

#[doc = r" One signed request bound privately to the live session that prepared it."]
#[doc = r""]
#[doc = r" This runtime wrapper is deliberately not serializable or constructible from"]
#[doc = r" raw event bytes. Callers archive a storage DTO borrowed from [`Self::prepared`]"]
#[doc = r" before consuming this value in `NwcRelaySession::send_prepared`."]
pub struct PreparedRelayRequest {
    pub(crate) prepared: PreparedRequest,
    pub(crate) session_marker: [u8; 32],
    pub(crate) generation: u16,
}

impl PreparedRelayRequest {
    #[doc = r" Exact decrypted bootstrap response that identifies this live session."]
    #[must_use]
    pub const fn bootstrap_response_id(&self) -> [u8; 32] {
        self.session_marker
    }

    #[doc = r" Session exchange count, including the bootstrap as call one."]
    #[doc = r""]
    #[doc = r" Durable callers require this to advance their archived prepared-call"]
    #[doc = r" count by exactly one; the first post-bootstrap request has count two."]
    #[must_use]
    pub const fn call_count(&self) -> u16 {
        self.generation
    }

    #[doc = r" Exact plaintext and signed event to durably archive before send."]
    #[must_use]
    pub const fn prepared(&self) -> &PreparedRequest {
        &self.prepared
    }
}

impl fmt::Debug for PreparedRelayRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedRelayRequest")
            .field("prepared", &self.prepared)
            .finish_non_exhaustive()
    }
}

#[doc = r" Decrypted response and the exact request and relay receipt that produced it."]
pub struct CompletedRelayCall {
    pub(crate) prepared: PreparedRequest,
    pub(crate) response: DecryptedResponse,
    pub(crate) receipt: RelayTransportReceipt,
}

impl CompletedRelayCall {
    #[doc = r" encrypted and signed request."]
    #[must_use]
    pub const fn prepared(&self) -> &PreparedRequest {
        &self.prepared
    }

    #[doc = r" Exact decrypted response, including decrypted decode failure record."]
    #[must_use]
    pub const fn response(&self) -> &DecryptedResponse {
        &self.response
    }

    #[doc = r" Bounded relay delivery receipt."]
    #[must_use]
    pub const fn transport_receipt(&self) -> RelayTransportReceipt {
        self.receipt
    }
}

impl fmt::Debug for CompletedRelayCall {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CompletedRelayCall")
            .field("prepared", &self.prepared)
            .field("response", &self.response)
            .field("receipt", &self.receipt)
            .finish()
    }
}
