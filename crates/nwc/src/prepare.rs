#![doc = r" Preparation of encrypted NWC request events for the read-only profile."]
use crate::{
    AuthorizedReadOnlyConnection, InfoEvent, NwcCredential, NwcError, NwcPublicConfig,
    PreparedAuthority, PreparedRequest,
};
use clams_source::nwc::Request;
use clams_source::nwc::{EventRecord, MAX_PLAINTEXT_BYTES, RequestTtl};
use nostr::{
    event::{EventBuilder, FinalizeEvent, Kind, Tag},
    key::PublicKey,
    nips::nip44::{self, Version},
    types::Timestamp,
};

#[doc = r" Effectfully encrypts and signs the bootstrap `get_info` request."]
#[doc = r""]
#[doc = r" The caller supplies time and a checked short lifetime. Randomness is used by"]
#[doc = r" native NIP-44 encryption and NIP-01 signing only inside this function."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects stale/mismatched info event, invalid time arithmetic, or"]
#[doc = r" native encoding, encryption, and signing failures."]
pub fn prepare_get_info(
    credential: &NwcCredential,
    config: &NwcPublicConfig,
    info: &InfoEvent,
    now: u64,
    ttl: RequestTtl,
) -> Result<PreparedRequest, NwcError> {
    if info.service_pubkey != config.service_pubkey() {
        return Err(NwcError::BindingMismatch);
    }
    if now < info.observed_at {
        return Err(NwcError::InvalidTime);
    }
    prepare(
        credential,
        config.native_service_pubkey(),
        PreparedAuthority::Bootstrap {
            info_event_id: info.event.event_id(),
        },
        Request::GetInfo,
        now,
        ttl,
    )
}

#[doc = r" Effectfully encrypts and signs one authorized closed read request."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects another credential, use outside the authorization"]
#[doc = r" interval, invalid time arithmetic, or native preparation failures."]
pub fn prepare_request(
    credential: &NwcCredential,
    authorization: &AuthorizedReadOnlyConnection,
    request: Request,
    now: u64,
    ttl: RequestTtl,
) -> Result<PreparedRequest, NwcError> {
    if credential.client_pubkey() != authorization.client_pubkey {
        return Err(NwcError::CredentialMismatch);
    }
    if now < authorization.authorized_at || now > authorization.expires_at {
        return Err(NwcError::AuthorizationExpired);
    }
    let request_expires_at = now
        .checked_add(ttl.seconds())
        .ok_or(NwcError::TimeOverflow)?;
    if request_expires_at > authorization.expires_at {
        return Err(NwcError::AuthorizationExpired);
    }
    prepare(
        credential,
        PublicKey::from_byte_array(authorization.service_pubkey),
        PreparedAuthority::Authorized {
            info_event_id: authorization.info_event_id,
            get_info_response_id: authorization.get_info_response_id(),
            authorized_at: authorization.authorized_at(),
            expires_at: authorization.expires_at(),
        },
        request,
        now,
        ttl,
    )
}

fn prepare(
    credential: &NwcCredential,
    service_pubkey: PublicKey,
    authority: PreparedAuthority,
    request: Request,
    now: u64,
    ttl: RequestTtl,
) -> Result<PreparedRequest, NwcError> {
    if now == 0 {
        return Err(NwcError::InvalidTime);
    }
    let expires_at = now
        .checked_add(ttl.seconds())
        .ok_or(NwcError::TimeOverflow)?;
    let plaintext = serde_json::to_vec(&request).map_err(NwcError::RequestEncoding)?;
    if plaintext.len() > MAX_PLAINTEXT_BYTES {
        return Err(NwcError::RequestTooLarge);
    }
    let encrypted = nip44::encrypt(
        credential.keys().secret_key(),
        &service_pubkey,
        &plaintext,
        Version::V2,
    )
    .map_err(NwcError::Encryption)?;
    let encryption_tag =
        Tag::parse(["encryption", "nip44_v2"]).map_err(NwcError::EventConstruction)?;
    let event = EventBuilder::new(Kind::WalletConnectRequest, encrypted)
        .tags([
            Tag::public_key(service_pubkey),
            encryption_tag,
            Tag::expiration(Timestamp::from_secs(expires_at)),
        ])
        .custom_created_at(Timestamp::from_secs(now))
        .finalize(credential.keys())
        .map_err(NwcError::Signing)?;
    let raw_event = serde_json::to_vec(&event).map_err(NwcError::EventEncoding)?;
    let record = EventRecord::from_event(raw_event, &event);
    Ok(PreparedRequest {
        request,
        plaintext,
        event: record,
        service_pubkey: service_pubkey.to_bytes(),
        client_pubkey: credential.client_pubkey(),
        authority,
        expires_at,
    })
}
