#![doc = "Validated identity text newtypes for source records."]
use std::{fmt, marker::PhantomData, str::FromStr};

use crate::DatasetKind;
use clams_ledger::ConnectionId;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

#[doc = r" A source or canonical identity validation error."]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IdentityError {
    #[doc = r" The supplied identity is empty."]
    #[error("{kind} must not be empty")]
    Empty {
        #[doc = r" The identity kind."]
        kind: &'static str,
    },
    #[doc = r" The supplied identity has surrounding whitespace."]
    #[error("{kind} must not have leading or trailing whitespace")]
    Untrimmed {
        #[doc = r" The identity kind."]
        kind: &'static str,
    },
    #[doc = r" The supplied identity contains a control character."]
    #[error("{kind} must not contain control characters")]
    ControlCharacter {
        #[doc = r" The identity kind."]
        kind: &'static str,
    },
}

fn validate_identity(value: &str, kind: &'static str) -> Result<String, IdentityError> {
    if value.is_empty() {
        return Err(IdentityError::Empty { kind });
    }
    if value.trim() != value {
        return Err(IdentityError::Untrimmed { kind });
    }
    if value.chars().any(char::is_control) {
        return Err(IdentityError::ControlCharacter { kind });
    }
    Ok(value.to_owned())
}

#[doc = r" The identity tag that distinguishes a [`TextId`]."]
pub trait TextIdTag {
    #[doc = r" The public type name shown by `Debug`."]
    const NAME: &'static str;
    #[doc = r" The identity kind used in validation errors."]
    const KIND: &'static str;
}

#[doc = r" A validated identity text tagged by its identity kind."]
#[doc = r""]
#[doc = r" The text is nonempty, trimmed, and free of control characters. `Display`,"]
#[doc = r" `FromStr`, and serde use the identity text unchanged."]
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextId<Tag> {
    text: String,
    tag: PhantomData<Tag>,
}

impl<Tag: TextIdTag> TextId<Tag> {
    #[doc = r" Validates and stores the identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`IdentityError`] for an empty, untrimmed, or control-bearing value."]
    pub fn new(value: &str) -> Result<Self, IdentityError> {
        validate_identity(value, Tag::KIND).map(|text| Self {
            text,
            tag: PhantomData,
        })
    }
}

impl<Tag> TextId<Tag> {
    #[doc = r" Returns the identity text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl<Tag> fmt::Display for TextId<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text.fmt(formatter)
    }
}

impl<Tag: TextIdTag> fmt::Debug for TextId<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple(Tag::NAME).field(&self.text).finish()
    }
}

impl<Tag: TextIdTag> FromStr for TextId<Tag> {
    type Err = IdentityError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl<Tag> Serialize for TextId<Tag> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.text)
    }
}

impl<'de, Tag: TextIdTag> Deserialize<'de> for TextId<Tag> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(&value).map_err(de::Error::custom)
    }
}

#[doc = r" Tags a [`TextId`] as a source record identity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceRecordIdTag {}

impl TextIdTag for SourceRecordIdTag {
    const NAME: &'static str = "SourceRecordId";
    const KIND: &'static str = "source record id";
}

#[doc = r" A source-scoped stable record identity."]
pub type SourceRecordId = TextId<SourceRecordIdTag>;

#[doc = "Tags validated text as an addressable retained event identity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventIdTag {}

impl TextIdTag for EventIdTag {
    const NAME: &'static str = "EventId";
    const KIND: &'static str = "event id";
}

#[doc = "A retained event key, including protocol entities and source-backed statement events."]
pub type EventId = TextId<EventIdTag>;

#[doc = r" Tags a [`TextId`] as a canonical entity identity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CanonicalEntityIdTag {}

impl TextIdTag for CanonicalEntityIdTag {
    const NAME: &'static str = "CanonicalEntityId";
    const KIND: &'static str = "canonical entity id";
}

#[doc = r" A versioned stable identity for a canonical protocol entity."]
pub type CanonicalEntityId = TextId<CanonicalEntityIdTag>;

#[doc = r" Tags a [`TextId`] as a protocol participant identity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ParticipantIdTag {}

impl TextIdTag for ParticipantIdTag {
    const NAME: &'static str = "ParticipantId";
    const KIND: &'static str = "participant id";
}

#[doc = r" A stable protocol participant identity, normally a node public key."]
pub type ParticipantId = TextId<ParticipantIdTag>;

#[doc = r" A globally scoped identity for one source observation."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ObservationKey {
    #[doc = r" The connection that supplied the observation."]
    #[serde(with = "connection_id_serde")]
    pub connection_id: ConnectionId,
    #[doc = r" The source dataset containing the record."]
    pub dataset: DatasetKind,
    #[doc = r" The stable identity assigned by, or derived from, that dataset."]
    pub source_id: SourceRecordId,
}

impl ObservationKey {
    #[doc = r" Constructs an observation key."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        dataset: DatasetKind,
        source_id: SourceRecordId,
    ) -> Self {
        Self {
            connection_id,
            dataset,
            source_id,
        }
    }
}

pub(crate) mod connection_id_serde {
    use clams_ledger::ConnectionId;
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S>(value: &ConnectionId, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&value.to_string())
    }

    pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<ConnectionId, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}
