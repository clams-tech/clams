#![doc = r" Bounded references and custody kinds."]

use super::LotError;
use clams_ledger::Timestamp;
use std::fmt;
use std::marker::PhantomData;

#[doc = r" Maximum UTF-8 byte length of an inventory identifier or evidence reference."]
pub const MAX_REFERENCE_BYTES: usize = 512;

fn validate(value: &str) -> Result<(), LotError> {
    if value.is_empty()
        || value.len() > MAX_REFERENCE_BYTES
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(LotError::InvalidReference);
    }
    Ok(())
}

#[doc = r" Bounded opaque caller text; `Kind` keeps different reference meanings distinct."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Reference<Kind> {
    text: String,
    kind: PhantomData<Kind>,
}
impl<Kind> Reference<Kind> {
    #[doc = r" Validates bounded, nonempty, trimmed text without control characters."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidReference`] for invalid text."]
    pub fn try_new(value: &str) -> Result<Self, LotError> {
        validate(value)?;
        Ok(Self {
            text: value.to_owned(),
            kind: PhantomData,
        })
    }
    #[doc = r" Returns the opaque reference text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }
}
impl<Kind> fmt::Display for Reference<Kind> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text.fmt(formatter)
    }
}

#[cfg(feature = "serde")]
impl<Kind> serde::Serialize for Reference<Kind> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

#[cfg(feature = "serde")]
impl<'de, Kind> serde::Deserialize<'de> for Reference<Kind> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::try_new(&text).map_err(serde::de::Error::custom)
    }
}

#[doc = r" Marker for [`CustodyId`]."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CustodyKind {}
#[doc = r" An opaque caller assertion of one custody location, independent of source connections."]
pub type CustodyId = Reference<CustodyKind>;

#[doc = r" Marker for [`PoolId`]."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PoolKind {}
#[doc = r" An opaque caller assertion of one economic owner pool."]
pub type PoolId = Reference<PoolKind>;

#[doc = r" Marker for [`EventId`]."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventKind {}
#[doc = r" An immutable event identity, globally unique within the caller stream."]
pub type EventId = Reference<EventKind>;

#[doc = r" Marker for [`TransferId`]."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TransferKind {}
#[doc = r" A stable transfer identity, independent of evidence revisions."]
pub type TransferId = Reference<TransferKind>;

#[doc = r" Marker for [`EvidenceRef`]."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EvidenceKind {}
#[doc = r" An opaque reference to evidence retained by the caller."]
pub type EvidenceRef = Reference<EvidenceKind>;

#[doc = "Causal inventory order, breaking timestamp ties by the caller’s ordering slot and immutable event identity."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EventKey {
    at: Timestamp,
    slot: EventId,
    identity: Option<EventId>,
}
impl EventKey {
    #[doc = "Constructs a causal key whose supplied identity orders events sharing its timestamp."]
    #[must_use]
    pub const fn new(at: Timestamp, id: EventId) -> Self {
        Self {
            at,
            slot: id,
            identity: None,
        }
    }
    #[doc = "Places this event at another slot within its instant, retaining its immutable identity."]
    #[must_use]
    pub fn ordered_as(self, slot: EventId) -> Self {
        let identity = self.identity.unwrap_or(self.slot);
        Self {
            at: self.at,
            identity: (identity != slot).then_some(identity),
            slot,
        }
    }
    pub(crate) fn with_id(&self, id: EventId) -> Self {
        let key = Self::new(self.at, id);
        if self.identity.is_some() {
            key.ordered_as(self.slot.clone())
        } else {
            key
        }
    }
    #[doc = r" Returns the caller-supplied causal timestamp."]
    #[must_use]
    pub const fn at(&self) -> Timestamp {
        self.at
    }
    #[doc = r" Returns the stable event identity."]
    #[must_use]
    pub const fn id(&self) -> &EventId {
        match &self.identity {
            Some(id) => id,
            None => &self.slot,
        }
    }
}
