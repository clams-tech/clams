#![doc = r" Read-only CLN rune validation against the Clams method profiles."]
use std::fmt;

use base64::{Engine as _, engine::general_purpose::URL_SAFE};
use runeauth::{Condition, Restriction};

mod authority;
mod error;
mod profile;
mod rejection;

use authority::require_read_only_authority;
pub use error::ClnRuneError;
pub use profile::ClnReadProfile;
pub use rejection::{ClnAuthorityError, ClnMissingMethods};

use crate::{
    MAX_CLN_RUNE_ALTERNATIVES, MAX_CLN_RUNE_BASE64_BYTES, MAX_CLN_RUNE_FIELD_BYTES,
    MAX_CLN_RUNE_RESTRICTIONS, MAX_CLN_RUNE_VALUE_BYTES,
};

const MAX_CLN_RUNE_ID: u64 = 9_223_372_036_854_775_807;

#[doc = r" A runtime-only Core Lightning rune whose method authority is read-only and"]
#[doc = r" covers one sync profile."]
#[doc = r""]
#[doc = r" The raw credential is private, is never formatted, and is not serializable or"]
#[doc = r" cloneable. Persist an application-owned secret reference and parse its value"]
#[doc = r" when constructing the live client."]
pub struct ClnRuneCredential {
    encoded: Box<str>,
    unique_id: u64,
    profile: ClnReadProfile,
}

impl ClnRuneCredential {
    #[doc = r" Validate a rune for the settlement-history profile."]
    #[doc = r""]
    #[doc = r" This verifies a static authority upper bound, not the authenticator,"]
    #[doc = r" revocation state, rate limits, or validity for a particular node."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects oversized, malformed, non-canonical, versioned, write-capable or"]
    #[doc = r" insufficient runes without returning any credential content."]
    pub fn parse(value: &str) -> Result<Self, ClnRuneError> {
        Self::parse_for_profile(value, ClnReadProfile::SettlementHistory)
    }

    #[doc = r" Validate a rune against one requested sync profile."]
    #[doc = r""]
    #[doc = r" A read-only superset is accepted, such as CLN's built-in `readonly` rune."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed or non-canonical runes, runes whose methods are not"]
    #[doc = r" provably read-only, and runes whose method restrictions can block a"]
    #[doc = r" profile method. An authority error names the blocked methods and the"]
    #[doc = r" `lightning-cli createrune` command for the profile, never rune content."]
    pub fn parse_for_profile(value: &str, profile: ClnReadProfile) -> Result<Self, ClnRuneError> {
        let restrictions = decode_restrictions(value)?;
        let unique_id = validate_unique_id(&restrictions)?;
        require_read_only_authority(&restrictions, profile)?;
        Ok(Self {
            encoded: value.into(),
            unique_id,
            profile,
        })
    }

    #[doc = r" Current CLN numeric identifier carried by the rune."]
    #[must_use]
    pub const fn unique_id(&self) -> u64 {
        self.unique_id
    }

    pub(crate) fn expose_for_rune_header(&self) -> &str {
        &self.encoded
    }

    pub(crate) const fn permits(&self, request: &clams_source::cln_rest::Request) -> bool {
        match request {
            clams_source::cln_rest::Request::ListChannelMoves(_)
            | clams_source::cln_rest::Request::ListChainMoves(_) => matches!(
                self.profile,
                ClnReadProfile::SettlementAndNativeMovements
                    | ClnReadProfile::SettlementAndNativeMovementsAndPeerChannels
                    | ClnReadProfile::NativeHistory
            ),
            clams_source::cln_rest::Request::ListPeerChannels(_) => matches!(
                self.profile,
                ClnReadProfile::SettlementAndNativeMovementsAndPeerChannels
                    | ClnReadProfile::NativeHistory
            ),
            clams_source::cln_rest::Request::ListFunds(_)
            | clams_source::cln_rest::Request::ListTransactions(_)
            | clams_source::cln_rest::Request::ListClosedChannels(_) => {
                matches!(self.profile, ClnReadProfile::NativeHistory)
            }
            clams_source::cln_rest::Request::GetInfo
            | clams_source::cln_rest::Request::ListInvoices(_)
            | clams_source::cln_rest::Request::ListForwards(_)
            | clams_source::cln_rest::Request::ListSendPays(_) => true,
        }
    }
}

impl fmt::Debug for ClnRuneCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ClnRuneCredential([redacted])")
    }
}

fn decode_restrictions(value: &str) -> Result<Vec<Restriction>, ClnRuneError> {
    if value.is_empty() || value.len() > MAX_CLN_RUNE_BASE64_BYTES {
        return Err(if value.len() > MAX_CLN_RUNE_BASE64_BYTES {
            ClnRuneError::TooLarge
        } else {
            ClnRuneError::InvalidEncoding
        });
    }
    validate_base64_characters(value)?;
    let decoded = URL_SAFE.decode(value)?;
    if URL_SAFE.encode(&decoded) != value || decoded.len() <= 32 {
        return Err(ClnRuneError::InvalidEncoding);
    }
    let encoded_restrictions = decoded.get(32..).ok_or(ClnRuneError::InvalidEncoding)?;
    if encoded_restrictions.is_empty() || !encoded_restrictions.iter().all(u8::is_ascii_graphic) {
        return Err(ClnRuneError::MalformedRestrictions);
    }
    let text = encoded_restrictions
        .iter()
        .map(|byte| char::from(*byte))
        .collect::<String>();
    parse_canonical_restrictions(&text)
}

fn validate_base64_characters(value: &str) -> Result<(), ClnRuneError> {
    let bytes = value.as_bytes();
    let content_end = bytes
        .iter()
        .position(|byte| *byte == b'=')
        .unwrap_or(bytes.len());
    let (content, padding) = bytes
        .split_at_checked(content_end)
        .ok_or(ClnRuneError::InvalidEncoding)?;
    let content_valid = content
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_'));
    if !content_valid || padding.len() > 2 || !padding.iter().all(|byte| *byte == b'=') {
        return Err(ClnRuneError::InvalidEncoding);
    }
    Ok(())
}

fn parse_canonical_restrictions(text: &str) -> Result<Vec<Restriction>, ClnRuneError> {
    let mut remaining = text;
    let mut restrictions = Vec::new();
    while !remaining.is_empty() {
        if restrictions.len() == MAX_CLN_RUNE_RESTRICTIONS {
            return Err(ClnRuneError::MalformedRestrictions);
        }

        let (restriction, next) = Restriction::decode(remaining, restrictions.is_empty())?;
        if next.len() >= remaining.len()
            || restriction.alternatives.len() > MAX_CLN_RUNE_ALTERNATIVES
            || restriction.alternatives.iter().any(|alternative| {
                alternative.get_field().len() > MAX_CLN_RUNE_FIELD_BYTES
                    || alternative.get_value().len() > MAX_CLN_RUNE_VALUE_BYTES
            })
        {
            return Err(ClnRuneError::MalformedRestrictions);
        }
        restrictions.push(restriction);
        remaining = next;
    }
    let canonical = restrictions
        .iter()
        .map(Restriction::encode)
        .collect::<Vec<_>>()
        .join("&");
    if canonical != text {
        return Err(ClnRuneError::MalformedRestrictions);
    }
    Ok(restrictions)
}

fn validate_unique_id(restrictions: &[Restriction]) -> Result<u64, ClnRuneError> {
    let [identifier] = restrictions
        .first()
        .ok_or(ClnRuneError::InvalidUniqueId)?
        .alternatives
        .as_slice()
    else {
        return Err(ClnRuneError::InvalidUniqueId);
    };
    if !identifier.get_field().is_empty() || identifier.get_condition() != Condition::Equal {
        return Err(ClnRuneError::InvalidUniqueId);
    }
    let value = identifier.get_value();
    if value.is_empty()
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        return Err(ClnRuneError::InvalidUniqueId);
    }
    let unique_id = value
        .bytes()
        .try_fold(0_u64, |total, digit| {
            total
                .checked_mul(10)?
                .checked_add(u64::from(digit.checked_sub(b'0')?))
        })
        .filter(|unique_id| *unique_id <= MAX_CLN_RUNE_ID)
        .ok_or(ClnRuneError::InvalidUniqueId)?;
    Ok(unique_id)
}
