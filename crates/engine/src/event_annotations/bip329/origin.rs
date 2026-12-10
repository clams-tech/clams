#![doc = "BIP-329 wallet key-origin resolution and multi-account transaction label disambiguation."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::ConnectionId;
use clams_source::EventId;
use clams_storage_sqlite::api::event_metadata::EventNote;
use clams_storage_sqlite::api::{PageLimit, StorageError};

use super::origin_descriptor::{
    OriginParseMode, normalize_bip329_origin, origins_match_with_placeholder,
};
use crate::connections::wallet_bip329_origin;
use crate::{EngineRead, JournalGenerationError, ProjectionError};

#[doc = "Outcome of matching per-origin BIP-329 transaction labels against one retained event's connections."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum OriginMatch {
    NoMatch,
    Matched(EventNote),
    Ambiguous,
}

impl EngineRead<'_> {
    pub(crate) fn connection_bip329_origin(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<String>, StorageError> {
        let Some(record) = self.connection_configuration(connection_id)? else {
            return Ok(None);
        };
        let Some(settings) = record.configuration.settings.as_ref() else {
            return Ok(None);
        };
        canonical_wallet_origin(settings)
    }

    #[doc = "Returns unambiguous canonical BIP-329 abbreviated descriptor origins for a batch of events."]
    #[doc = ""]
    #[doc = "Emits an origin for an event only when journals are fresh and every retained connection"]
    #[doc = "referencing that event shares the same BIP-329 abbreviated descriptor origin."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored identity, configuration decoding or SQLite read errors."]
    pub fn event_bip329_origins(
        &self,
        event_ids: &[EventId],
    ) -> Result<BTreeMap<EventId, String>, StorageError> {
        if event_ids.is_empty() || !self.journals_are_fresh()? {
            return Ok(BTreeMap::new());
        }
        let connections_by_event = self.event_connection_ids_batch(event_ids)?;
        let unique_connections: Vec<ConnectionId> = connections_by_event
            .values()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let origins_by_connection = self.connection_bip329_origins_map(&unique_connections)?;
        let mut origins_by_event = BTreeMap::new();
        for (event_id, connections) in connections_by_event {
            if let Some(shared) = shared_origin(&connections, &origins_by_connection) {
                origins_by_event.insert(event_id, shared);
            }
        }
        Ok(origins_by_event)
    }

    fn journals_are_fresh(&self) -> Result<bool, StorageError> {
        match self.fresh_generation() {
            Ok(_) => Ok(true),
            Err(ProjectionError::Generation(
                JournalGenerationError::Missing | JournalGenerationError::Stale,
            )) => Ok(false),
            Err(ProjectionError::SourceStorage(error)) => Err(error),
            Err(error) => Err(StorageError::Corruption(error.to_string())),
        }
    }

    pub(super) fn connection_bip329_origins_map(
        &self,
        connection_ids: &[ConnectionId],
    ) -> Result<BTreeMap<ConnectionId, Option<String>>, StorageError> {
        let mut origins = BTreeMap::new();
        let limit = PageLimit::default();
        let chunk_size = usize::try_from(limit.rows()).unwrap_or(100).max(1);
        for chunk in connection_ids.chunks(chunk_size) {
            let records = self.connection_configurations_batch(chunk, limit)?;
            for (connection_id, record) in chunk.iter().copied().zip(records) {
                let origin = match record.and_then(|entry| entry.configuration.settings) {
                    Some(settings) => canonical_wallet_origin(&settings)?,
                    None => None,
                };
                origins.insert(connection_id, origin);
            }
        }
        Ok(origins)
    }
}

fn canonical_wallet_origin(
    settings: &clams_storage_sqlite::api::catalogue::ConnectionSettings,
) -> Result<Option<String>, StorageError> {
    let Some(origin) = wallet_bip329_origin(settings)? else {
        return Ok(None);
    };
    normalize_bip329_origin(&origin, OriginParseMode::Export)
        .map(Some)
        .ok_or_else(|| {
            StorageError::Corruption("derived wallet BIP-329 origin is not canonical".to_owned())
        })
}

fn shared_origin(
    connections: &[ConnectionId],
    origins_by_connection: &BTreeMap<ConnectionId, Option<String>>,
) -> Option<String> {
    let mut iter = connections.iter();
    let first = origins_by_connection.get(iter.next()?)?.as_deref()?;
    for connection_id in iter {
        let current = origins_by_connection.get(connection_id)?.as_deref()?;
        if current != first {
            return None;
        }
    }
    Some(first.to_owned())
}

pub(super) fn resolve_origin_labels(
    origin_labels: &BTreeMap<Option<String>, EventNote>,
    connection_origins: &[Option<&str>],
) -> OriginMatch {
    if origin_labels.is_empty() {
        return OriginMatch::NoMatch;
    }
    let known: BTreeSet<&str> = connection_origins.iter().flatten().copied().collect();
    let has_unknown =
        connection_origins.is_empty() || connection_origins.iter().any(Option::is_none);

    if !has_unknown {
        return match_known_origins(origin_labels, &known);
    }
    if !known.is_empty() {
        let specific = match_known_origins(origin_labels, &known);
        if !matches!(specific, OriginMatch::NoMatch) {
            return specific;
        }
    }
    match_unique_note(origin_labels.values())
}

fn match_known_origins(
    origin_labels: &BTreeMap<Option<String>, EventNote>,
    known: &BTreeSet<&str>,
) -> OriginMatch {
    let exact: Vec<&EventNote> = origin_labels
        .iter()
        .filter_map(|(origin, note)| {
            origin
                .as_deref()
                .filter(|value| known.contains(value))
                .map(|_| note)
        })
        .collect();
    if !exact.is_empty() {
        return match_unique_note(exact.into_iter());
    }
    let placeholder: Vec<&EventNote> = origin_labels
        .iter()
        .filter_map(|(origin, note)| {
            origin
                .as_deref()
                .filter(|value| {
                    known
                        .iter()
                        .any(|expected| origins_match_with_placeholder(value, expected))
                })
                .map(|_| note)
        })
        .collect();
    if !placeholder.is_empty() {
        return match_unique_note(placeholder.into_iter());
    }
    origin_labels
        .get(&None)
        .cloned()
        .map_or(OriginMatch::NoMatch, OriginMatch::Matched)
}

fn match_unique_note<'a>(mut notes: impl Iterator<Item = &'a EventNote>) -> OriginMatch {
    let Some(first) = notes.next() else {
        return OriginMatch::NoMatch;
    };
    if notes.all(|note| note == first) {
        OriginMatch::Matched(first.clone())
    } else {
        OriginMatch::Ambiguous
    }
}
