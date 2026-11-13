#![doc = r" Reading and verification of NWC info events and encrypted responses."]
use crate::{DecryptedResponse, InfoEvent, NwcCredential, NwcPublicConfig, PreparedRequest};
use clams_source::nwc::{
    Limits, MAX_PLAINTEXT_BYTES, RejectedEvent, Rejection, RejectionReason, decode_response,
    parse_event, validate_info_fields, validate_response_fields,
};
use nostr::key::PublicKey;
use nostr::nips::nip44;

#[doc = r" Accepts an exact kind-13194 info event from the configured relay and selects NIP-44 v2."]
#[doc = r""]
#[doc = r" Info-event content is retained as an event record but does not declare the"]
#[doc = r" connection's authority. Authorization later uses encrypted `get_info`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a redacted typed failure and retains exact rejected bytes whenever"]
#[doc = r" they fit the signed-event byte bound."]
pub fn read_info_event(
    config: &NwcPublicConfig,
    raw_event: &[u8],
    observed_at: u64,
) -> Result<InfoEvent, RejectedEvent> {
    if observed_at == 0 {
        return Err(RejectedEvent::retaining(
            RejectionReason::InvalidTime,
            raw_event,
        ));
    }
    let received = parse_event(raw_event)?;
    if let Err(reason) = validate_info_fields(&received.event) {
        return Err(received.reject(reason));
    }
    let service_pubkey = config.native_service_pubkey().to_bytes();
    Ok(InfoEvent {
        event: received.into_record(),
        observed_at,
        service_pubkey,
    })
}

#[doc = r" Accepts, request-binds, and decrypts one NWC response event from the configured relay."]
#[doc = r""]
#[doc = r" The event ID and signature are trusted as delivered; the payload is decrypted"]
#[doc = r" with the configured wallet service key. Missing"]
#[doc = r" response `encryption` is accepted only because the mandatory `e` tag binds"]
#[doc = r" the response to this locally prepared NIP-44 v2 request. Successfully"]
#[doc = r" decrypted bytes are retained even when source decoding returns a typed"]
#[doc = r" error."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a redacted typed failure and retains exact rejected bytes whenever"]
#[doc = r" they fit the signed-event byte bound."]
pub fn read_response(
    credential: &NwcCredential,
    prepared: &PreparedRequest,
    raw_event: &[u8],
    received_at: u64,
    limits: Limits,
) -> Result<DecryptedResponse, RejectedEvent> {
    if received_at == 0 {
        return Err(RejectedEvent::retaining(
            RejectionReason::InvalidTime,
            raw_event,
        ));
    }
    if credential.client_pubkey() != prepared.client_pubkey {
        return Err(RejectedEvent::retaining(
            RejectionReason::CredentialMismatch,
            raw_event,
        ));
    }
    let received = parse_event(raw_event)?;
    if received_at < prepared.event.created_at() || received_at > prepared.expires_at {
        return Err(received.reject(RejectionReason::RequestExpired));
    }
    if let Err(rejection) = validate_response_fields(
        &received.event,
        prepared.client_pubkey,
        prepared.event.event_id(),
    ) {
        return Err(received.reject(rejection));
    }
    let service = PublicKey::from_byte_array(prepared.service_pubkey);
    let plaintext = match nip44::decrypt_to_bytes(
        credential.keys().secret_key(),
        &service,
        received.event.content.as_bytes(),
    ) {
        Ok(plaintext) => plaintext,
        Err(error) => {
            return Err(received.reject(Rejection::caused_by(RejectionReason::Decryption)(error)));
        }
    };
    if plaintext.len() > MAX_PLAINTEXT_BYTES {
        return Err(received.reject(RejectionReason::PlaintextTooLarge));
    }
    let decoded = decode_response(&prepared.request, &plaintext, limits);
    let event = received.into_record();
    Ok(DecryptedResponse {
        request: prepared.request.clone(),
        event,
        plaintext,
        decoded,
        request_event_id: prepared.event.event_id(),
        info_event_id: prepared.authority.info_event_id(),
        service_pubkey: prepared.service_pubkey,
        client_pubkey: prepared.client_pubkey,
        received_at,
    })
}
