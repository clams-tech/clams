#![doc = r" Validated identifiers used by journal groups and postings."]
#![doc = r""]
#![doc = r" Text validation and posting-ID encoding take linear time in the supplied"]
#![doc = r" text length. This module deliberately imposes no arbitrary text-size limit;"]
#![doc = r" callers must bound ingestion according to the limits of their own source."]

use std::fmt;
use std::marker::PhantomData;
use std::str::FromStr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use thiserror::Error;
use uuid::{Uuid, Variant};

#[doc = r" An error returned while parsing or validating a ledger identifier."]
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
        #[doc = r" The UUID parser error."]
        #[source]
        source: uuid::Error,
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
    let uuid =
        Uuid::parse_str(value).map_err(|source| IdError::InvalidUuid { identifier, source })?;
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

    #[doc = r" Returns the validated UUID value."]
    #[must_use]
    pub const fn into_uuid(self) -> Uuid {
        self.uuid
    }
}

impl<Tag: UuidIdTag> TryFrom<Uuid> for UuidId<Tag> {
    type Error = IdError;

    fn try_from(value: Uuid) -> Result<Self, Self::Error> {
        validate_uuid(value, Tag::LABEL).map(Self::from_validated)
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

#[doc = r" An opaque, caller-supplied identity for one logical journal group."]
#[doc = r""]
#[doc = r" Callers must assign a stable, collision-free namespace across unrelated"]
#[doc = r" sources and streams. When multiple source observations describe one logical"]
#[doc = r" event, callers should correlate them before assigning this identifier. The"]
#[doc = r" ledger treats the value as opaque and never parses embedded namespaces."]
#[doc = r""]
#[doc = r" A journal ID may contain Unicode, but must be trimmed, nonempty, and free of"]
#[doc = r" Unicode control characters. Validation takes linear time in its UTF-8 length."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JournalId(String);

#[doc = r" A precise error returned while validating opaque journal identifier text."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum JournalIdError {
    #[doc = r" The identifier is empty."]
    #[error("journal id must not be empty")]
    Empty,
    #[doc = r" The identifier has leading or trailing whitespace."]
    #[error("journal id must not have leading or trailing whitespace")]
    Untrimmed,
    #[doc = r" The identifier contains a Unicode control character."]
    #[error("journal id must not contain control characters")]
    ControlCharacter,
}

impl JournalId {
    #[doc = r" Validates and stores opaque journal identifier text."]
    #[doc = r""]
    #[doc = r" Empty values, leading or trailing whitespace, and Unicode control"]
    #[doc = r" characters are rejected. No arbitrary length limit is imposed."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`JournalIdError`] for an empty, untrimmed, or control-bearing"]
    #[doc = r" value."]
    pub fn try_from_text(value: &str) -> Result<Self, JournalIdError> {
        if value.is_empty() {
            return Err(JournalIdError::Empty);
        }
        if value.trim() != value {
            return Err(JournalIdError::Untrimmed);
        }
        if value.chars().any(char::is_control) {
            return Err(JournalIdError::ControlCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Validates and stores an opaque journal identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`IdError`] when `value` is empty, untrimmed, or contains a"]
    #[doc = r" Unicode control character."]
    pub fn new(value: &str) -> Result<Self, IdError> {
        Self::try_from_text(value).map_err(|error| match error {
            JournalIdError::Empty => IdError::EmptyJournalId,
            JournalIdError::Untrimmed => IdError::UntrimmedJournalId,
            JournalIdError::ControlCharacter => IdError::JournalIdControlCharacter,
        })
    }

    #[doc = r" Returns the opaque journal identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for JournalId {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl fmt::Display for JournalId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[doc = r" A stable identifier for one posting line within a journal group."]
#[doc = r""]
#[doc = r" Line identifiers contain one or more printable, non-space ASCII bytes."]
#[doc = r" Validation takes linear time in the supplied length."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineId(String);

impl LineId {
    #[doc = r" Validates and stores a posting line identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`IdError`] when `value` is empty or contains anything except"]
    #[doc = r" printable, non-space ASCII."]
    pub fn new(value: &str) -> Result<Self, IdError> {
        if value.is_empty() {
            return Err(IdError::EmptyLineId);
        }
        if !value.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(IdError::InvalidLineIdCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Returns the line identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for LineId {
    type Err = IdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl fmt::Display for LineId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[doc = r" A deterministic identity for one posting line in a journal group."]
#[doc = r""]
#[doc = r" Its ASCII `je:v1` representation includes only a base64url encoding of the"]
#[doc = r" opaque journal ID and the line ID. Classification, source attribution,"]
#[doc = r" account mapping, amount, and timestamp do not affect posting identity."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PostingId(String);

impl PostingId {
    #[doc = r" Constructs a posting identity from validated journal and line IDs."]
    #[doc = r""]
    #[doc = r" Encoding takes linear time in the journal and line text lengths."]
    #[must_use]
    pub fn new(journal_id: &JournalId, line_id: &LineId) -> Self {
        let encoded_journal_id = URL_SAFE_NO_PAD.encode(journal_id.as_str().as_bytes());
        Self(format!("je:v1:{encoded_journal_id}:{}", line_id.as_str()))
    }

    #[doc = r" Returns the stable posting identity text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PostingId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

