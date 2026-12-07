#![doc = r" Validated identifiers used by journal groups and postings."]
#![doc = r""]
#![doc = r" Text validation and posting-ID encoding take linear time in the supplied"]
#![doc = r" text length. This module deliberately imposes no arbitrary text-size limit;"]
#![doc = r" callers must bound ingestion according to the limits of their own source."]

use std::fmt;
use std::marker::PhantomData;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;
use uuid::{Uuid, Variant};

mod journal_ids;
mod sha256;
pub use journal_ids::{JournalId, JournalIdError, LineId, PostingId};

#[doc = r" Failure to parse a hyphenated UUID string."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[error("{0}")]
pub struct UuidParseError(String);

#[doc = r" An error returned while parsing or validating a ledger identifier."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum IdError {
    #[doc = r" A UUID string has leading or trailing whitespace."]
    #[error("{identifier} must not have leading or trailing whitespace")]
    UntrimmedUuid {
        #[doc = r" The kind of identifier being parsed."]
        identifier: &'static str,
    },
    #[doc = r" A UUID string could not be parsed."]
    #[error("{identifier} must be a UUID")]
    InvalidUuid {
        #[doc = r" The kind of identifier being parsed."]
        identifier: &'static str,
        #[doc = r" Sanitized UUID parse error."]
        #[source]
        source: UuidParseError,
    },
    #[doc = r" A UUID is nil."]
    #[error("{identifier} must not be nil")]
    NilUuid {
        #[doc = r" The kind of identifier being validated."]
        identifier: &'static str,
    },
    #[doc = r" A UUID does not use the RFC 4122 variant."]
    #[error("{identifier} must use the RFC 4122 variant")]
    InvalidUuidVariant {
        #[doc = r" The kind of identifier being validated."]
        identifier: &'static str,
    },
    #[doc = r" A journal identifier is empty."]
    #[error("journal id must not be empty")]
    EmptyJournalId,
    #[doc = r" A journal identifier has leading or trailing whitespace."]
    #[error("journal id must not have leading or trailing whitespace")]
    UntrimmedJournalId,
    #[doc = r" A journal identifier contains a Unicode control character."]
    #[error("journal id must not contain control characters")]
    JournalIdControlCharacter,
    #[doc = r" A posting line identifier is empty."]
    #[error("line id must not be empty")]
    EmptyLineId,
    #[doc = r" A posting line identifier contains a byte outside printable, non-space ASCII."]
    #[error("line id must contain only printable, non-space ASCII")]
    InvalidLineIdCharacter,
}

fn validate_uuid(uuid: Uuid, identifier: &'static str) -> Result<Uuid, IdError> {
    if uuid.is_nil() {
        return Err(IdError::NilUuid { identifier });
    }
    if uuid.get_variant() != Variant::RFC4122 {
        return Err(IdError::InvalidUuidVariant { identifier });
    }
    Ok(uuid)
}

fn parse_uuid(value: &str, identifier: &'static str) -> Result<Uuid, IdError> {
    if value.trim() != value {
        return Err(IdError::UntrimmedUuid { identifier });
    }
    let uuid = Uuid::parse_str(value).map_err(|source| IdError::InvalidUuid {
        identifier,
        source: UuidParseError(source.to_string()),
    })?;
    validate_uuid(uuid, identifier)
}

#[doc = r" The identifier tag that distinguishes a [`UuidId`]."]
pub trait UuidIdTag {
    #[doc = r" The public type name shown by `Debug`."]
    const NAME: &'static str;
    #[doc = r" The identifier label used in validation errors."]
    const LABEL: &'static str;
}

#[doc = r" A validated, non-nil RFC 4122 UUID identifier tagged by its identifier kind."]
#[doc = r""]
#[doc = r" `Display` and `FromStr` use the hyphenated UUID form. Parsing rejects"]
#[doc = r" surrounding whitespace, nil UUIDs, and non-RFC 4122 variants."]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UuidId<Tag> {
    uuid: Uuid,
    tag: PhantomData<Tag>,
}

impl<Tag> UuidId<Tag> {
    const fn from_validated(uuid: Uuid) -> Self {
        Self {
            uuid,
            tag: PhantomData,
        }
    }

    #[doc = r" Returns the big-endian 16-byte representation."]
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        self.uuid.as_bytes()
    }

    #[doc = r" Consumes this identifier and returns its big-endian 16-byte representation."]
    #[must_use]
    pub const fn to_bytes(self) -> [u8; 16] {
        self.uuid.into_bytes()
    }

    #[doc = r" Returns the 128-bit big-endian integer representation."]
    #[must_use]
    pub const fn to_u128(self) -> u128 {
        self.uuid.as_u128()
    }
}

impl<Tag: UuidIdTag> UuidId<Tag> {
    #[doc = r" Validates big-endian UUID bytes as a non-nil RFC 4122 identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`IdError::NilUuid`] or [`IdError::InvalidUuidVariant`]."]
    pub fn try_from_bytes(bytes: [u8; 16]) -> Result<Self, IdError> {
        validate_uuid(Uuid::from_bytes(bytes), Tag::LABEL).map(Self::from_validated)
    }

    #[doc = r" Validates a 128-bit UUID integer as a non-nil RFC 4122 identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`IdError::NilUuid`] or [`IdError::InvalidUuidVariant`]."]
    pub fn try_from_u128(value: u128) -> Result<Self, IdError> {
        validate_uuid(Uuid::from_u128(value), Tag::LABEL).map(Self::from_validated)
    }
}

impl<Tag: UuidIdTag> TryFrom<[u8; 16]> for UuidId<Tag> {
    type Error = IdError;

    fn try_from(bytes: [u8; 16]) -> Result<Self, Self::Error> {
        Self::try_from_bytes(bytes)
    }
}

impl<Tag: UuidIdTag> FromStr for UuidId<Tag> {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_uuid(value, Tag::LABEL).map(Self::from_validated)
    }
}

impl<Tag> fmt::Display for UuidId<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.uuid.hyphenated().fmt(formatter)
    }
}

impl<Tag: UuidIdTag> fmt::Debug for UuidId<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple(Tag::NAME).field(&self.uuid).finish()
    }
}

impl<Tag> Serialize for UuidId<Tag> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de, Tag: UuidIdTag> Deserialize<'de> for UuidId<Tag> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_str(&text).map_err(serde::de::Error::custom)
    }
}

#[doc = r" Tags a [`UuidId`] as a ledger account identifier."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccountIdTag {}

impl UuidIdTag for AccountIdTag {
    const NAME: &'static str = "AccountId";
    const LABEL: &'static str = "account id";
}

#[doc = r" A validated ledger account identifier."]
pub type AccountId = UuidId<AccountIdTag>;

impl AccountId {
    #[doc = r" Constructs an account identifier by setting the RFC 4122 variant bits."]
    #[doc = r""]
    #[doc = r" The high two bits of the ninth byte (index 8) are normalized to `10`."]
    #[doc = r" Every other bit is preserved, including the UUID version bits."]
    #[must_use]
    pub fn from_bytes_with_rfc4122_variant(bytes: [u8; 16]) -> Self {
        Self::from_validated(
            uuid::Builder::from_bytes(bytes)
                .with_variant(Variant::RFC4122)
                .into_uuid(),
        )
    }
}

#[doc = r" Tags a [`UuidId`] as an asset identifier."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssetIdTag {}

impl UuidIdTag for AssetIdTag {
    const NAME: &'static str = "AssetId";
    const LABEL: &'static str = "asset id";
}

#[doc = r" A validated identifier for an asset and its unit."]
pub type AssetId = UuidId<AssetIdTag>;

#[doc = r" Tags a [`UuidId`] as a wallet connection identifier."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConnectionIdTag {}

impl UuidIdTag for ConnectionIdTag {
    const NAME: &'static str = "ConnectionId";
    const LABEL: &'static str = "connection id";
}

#[doc = r" A validated identifier for the wallet connection that supplied a posting."]
pub type ConnectionId = UuidId<ConnectionIdTag>;

#[doc = r" Tags a [`UuidId`] as a local Bitcoin onchain source identifier."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OnchainSourceIdTag {}

impl UuidIdTag for OnchainSourceIdTag {
    const NAME: &'static str = "OnchainSourceId";
    const LABEL: &'static str = "onchain source id";
}

#[doc = r" A validated identifier for a local Bitcoin onchain data source."]
pub type OnchainSourceId = UuidId<OnchainSourceIdTag>;

