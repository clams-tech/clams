#![doc = "Validation of NWC info event fields."]
use super::{Rejection, RejectionReason};
use crate::nwc::MAX_NIP44_ENCODED_BYTES;
use nostr::{
    event::{Event, EventId, Kind, Tag},
    key::PublicKey,
};
use std::collections::BTreeSet;

const MAX_INFO_CONTENT_BYTES: usize = 4096;

fn advertises_nip44_v2(tags: &[Tag]) -> bool {
    let encryption: Vec<&Tag> = tags
        .iter()
        .filter(|tag| tag.kind() == "encryption")
        .collect();
    let [tag] = encryption.as_slice() else {
        return false;
    };
    let [_, modes] = tag.as_slice() else {
        return false;
    };
    let tokens: Vec<&str> = modes.split(' ').collect();
    let unique: BTreeSet<&str> = tokens.iter().copied().collect();
    !tokens.is_empty()
        && tokens.iter().all(|token| !token.is_empty())
        && unique.len() == tokens.len()
        && tokens.iter().filter(|token| **token == "nip44_v2").count() == 1
}

#[doc = r" Checks the kind, size and NIP-44 v2 advertisement of a kind-13194 info event."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the first violated reason."]
pub fn validate_info_fields(event: &Event) -> Result<(), RejectionReason> {
    if event.kind != Kind::WalletConnectInfo {
        return Err(RejectionReason::WrongKind);
    }
    if event.content.len() > MAX_INFO_CONTENT_BYTES {
        return Err(RejectionReason::EventStructureTooLarge);
    }
    if !advertises_nip44_v2(&event.tags) {
        return Err(RejectionReason::MissingNip44V2);
    }
    Ok(())
}

#[doc = r" Checks the kind, ciphertext bound and tags of a kind-23195 response event."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the first violated reason."]
pub fn validate_response_fields(
    event: &Event,
    client: [u8; 32],
    request_event_id: [u8; 32],
) -> Result<(), Rejection> {
    if event.kind != Kind::WalletConnectResponse {
        return Err(RejectionReason::WrongKind.into());
    }
    if event.content.len() > MAX_NIP44_ENCODED_BYTES {
        return Err(RejectionReason::CiphertextTooLarge.into());
    }
    validate_response_tags(&event.tags, client, request_event_id)
}

fn recipient_tag(tags: &[Tag]) -> Result<PublicKey, Rejection> {
    let recipients = exact_tag_values(tags, "p")?;
    let [recipient] = recipients.as_slice() else {
        return Err(RejectionReason::InvalidTags.into());
    };
    PublicKey::from_hex(recipient).map_err(Rejection::caused_by(RejectionReason::InvalidTags))
}

fn validate_response_tags(
    tags: &[Tag],
    client_pubkey: [u8; 32],
    request_event_id: [u8; 32],
) -> Result<(), Rejection> {
    if recipient_tag(tags)?.to_bytes() != client_pubkey {
        return Err(RejectionReason::WrongRecipient.into());
    }

    let references = exact_tag_values(tags, "e")?;
    let [reference] = references.as_slice() else {
        return Err(RejectionReason::InvalidTags.into());
    };
    let reference =
        EventId::from_hex(reference).map_err(Rejection::caused_by(RejectionReason::InvalidTags))?;
    if reference.to_bytes() != request_event_id {
        return Err(RejectionReason::WrongRequest.into());
    }

    let ciphers = exact_tag_values(tags, "encryption")?;
    match ciphers.as_slice() {
        [] => Ok(()),
        [cipher] if *cipher == "nip44_v2" => Ok(()),
        [_] => Err(RejectionReason::UnsupportedCipher.into()),
        _ => Err(RejectionReason::InvalidTags.into()),
    }
}

fn exact_tag_values<'a>(tags: &'a [Tag], kind: &str) -> Result<Vec<&'a str>, RejectionReason> {
    tags.iter()
        .filter(|tag| tag.kind() == kind)
        .map(|tag| {
            let [_, value] = tag.as_slice() else {
                return Err(RejectionReason::InvalidTags);
            };
            Ok(value.as_str())
        })
        .collect()
}
