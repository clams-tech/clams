#![doc = "Chooses the onchain source a connection uses when its settings name none."]

use crate::EngineRead;
use clams_ledger::OnchainSourceId;
use clams_storage_sqlite::api::catalogue::{OnchainChain, OnchainSourceDefinition};
use clams_storage_sqlite::api::{PageLimit, StorageError};
use std::fmt;

#[doc = "One live onchain source on the requested chain, named so the user can pick it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OnchainSourceCandidate {
    #[doc = "Catalogue identity to set as the connection's `source_id`."]
    pub id: OnchainSourceId,
    #[doc = "The source's user-chosen label."]
    pub label: String,
}

#[doc = "Why no onchain source could be chosen for settings that omit `source_id`."]
#[derive(Debug, thiserror::Error)]
pub enum DefaultOnchainSourceError {
    #[doc = "No live onchain source serves the connection's chain."]
    #[error(
        "no {chain} onchain source is registered; add one with onchain add --chain {chain}, or set source_id in the settings"
    )]
    NoSource {
        #[doc = "Chain the connection reads."]
        chain: OnchainChain,
    },
    #[doc = "Several live onchain sources serve the connection's chain, so the choice is the user's."]
    #[error("{}", SeveralSources(*chain, candidates))]
    SeveralSources {
        #[doc = "Chain the connection reads."]
        chain: OnchainChain,
        #[doc = "Every live source on that chain, in catalogue identity order."]
        candidates: Vec<OnchainSourceCandidate>,
    },
    #[doc = "The onchain source catalogue could not be read."]
    #[error("onchain sources could not be read")]
    Storage(#[from] StorageError),
}

struct SeveralSources<'error>(OnchainChain, &'error [OnchainSourceCandidate]);

impl fmt::Display for SeveralSources<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} {} onchain sources are registered; set source_id in the settings to one of:",
            self.1.len(),
            self.0
        )?;
        for (index, candidate) in self.1.iter().enumerate() {
            let separator = if index == 0 { " " } else { ", " };
            write!(
                formatter,
                "{separator}\"{}\" ({})",
                candidate.label, candidate.id
            )?;
        }
        Ok(())
    }
}

#[doc = "The only source in `sources` that serves `chain`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects when no source or more than one source serves `chain`."]
fn choose(
    chain: OnchainChain,
    sources: impl IntoIterator<Item = OnchainSourceDefinition>,
) -> Result<OnchainSourceId, DefaultOnchainSourceError> {
    let candidates: Vec<OnchainSourceCandidate> = sources
        .into_iter()
        .filter(|source| source.chain == chain)
        .map(|source| OnchainSourceCandidate {
            id: source.id,
            label: source.label,
        })
        .collect();
    match candidates.as_slice() {
        [] => Err(DefaultOnchainSourceError::NoSource { chain }),
        [only] => Ok(only.id),
        [_, _, ..] => Err(DefaultOnchainSourceError::SeveralSources { chain, candidates }),
    }
}

impl EngineRead<'_> {
    #[doc = "The onchain source for settings that omit `source_id`: the only live source on `chain`."]
    #[doc = ""]
    #[doc = "Callers store the returned identity, so sources added later never change the connection."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects when no live source or several live sources serve `chain`, naming each candidate;"]
    #[doc = "the caller then asks for an explicit `source_id`. Returns catalogue read failures."]
    pub fn default_onchain_source(
        &self,
        chain: OnchainChain,
    ) -> Result<OnchainSourceId, DefaultOnchainSourceError> {
        let mut sources = Vec::new();
        let mut cursor = None;
        loop {
            let page = self.onchain_sources(cursor.as_ref(), PageLimit::default())?;
            sources.extend(page.items.into_iter().map(|record| record.definition));
            cursor = page.next;
            if cursor.is_none() {
                return choose(chain, sources);
            }
        }
    }
}
