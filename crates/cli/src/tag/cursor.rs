#![doc = "Binds native tag continuations to their book, query, annotation state and journal generation."]

use clams_engine::EngineRead;
use clams_ledger::Generation;
use clams_source::EventId;
use clams_storage_sqlite::api::{RootInfo, event_metadata::EventTag};
use serde::{Deserialize, Serialize};

use crate::storage::CliResult;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Query {
    List,
    Get { tag: String },
    Orphans,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    root: RootInfo,
    generation: Option<Generation>,
    query: Query,
    after: String,
}

impl Cursor {
    pub(super) fn decode(
        read: &EngineRead<'_>,
        query: Query,
        encoded: Option<&str>,
    ) -> CliResult<Option<Self>> {
        let Some(encoded) = encoded else {
            return Ok(None);
        };
        let cursor: Self = serde_json::from_str(encoded)?;
        let expected = Self::at(read, query, cursor.after.clone())?;
        if cursor != expected {
            return Err("tag cursor belongs to another book, query or committed state; restart without --cursor".into());
        }
        Ok(Some(cursor))
    }

    pub(super) fn next(
        read: &EngineRead<'_>,
        query: Query,
        after: Option<String>,
    ) -> CliResult<Option<Self>> {
        after.map(|after| Self::at(read, query, after)).transpose()
    }

    pub(super) fn after(&self) -> &str {
        &self.after
    }

    fn at(read: &EngineRead<'_>, query: Query, after: String) -> CliResult<Self> {
        match &query {
            Query::List => {
                EventTag::require_canonical(&after)?;
            }
            Query::Get { .. } | Query::Orphans => {
                EventId::new(&after)?;
            }
        }
        Ok(Self {
            root: read.root_info()?,
            generation: read
                .active_generation()?
                .map(|generation| generation.generation),
            query,
            after,
        })
    }
}

pub(super) fn message(mut text: String, next: Option<&Cursor>) -> CliResult<String> {
    if let Some(next) = next {
        crate::presentation::push_continuation(&mut text, &serde_json::to_string(next)?);
    }
    Ok(text)
}
