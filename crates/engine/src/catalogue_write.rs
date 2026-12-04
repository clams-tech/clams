#![doc = r" Names the catalogue record behind a rejected single-record write."]

use crate::EngineRead;
use clams_ledger::{AssetId, OnchainSourceId};
use clams_storage_sqlite::api::QuotedText;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::OnchainSourceRecord;
use std::fmt;

#[doc = r" One catalogue record addressed by a single-record write."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogueRecord {
    #[doc = r" A ledger asset definition."]
    Asset(AssetId),
    #[doc = r" An onchain data source."]
    OnchainSource(OnchainSourceId),
}

impl fmt::Display for CatalogueRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(id) => write!(formatter, "asset {id}"),
            Self::OnchainSource(id) => write!(formatter, "onchain source {id}"),
        }
    }
}

#[doc = r" Why a single-record catalogue write was rejected."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum CatalogueWriteError {
    #[doc = r" The record does not exist."]
    #[error("{0} does not exist")]
    Missing(CatalogueRecord),
    #[doc = r" The record was deleted, and its identity cannot be reused."]
    #[error("{0} was deleted, and deleted ids cannot be reused")]
    Retired(CatalogueRecord),
    #[doc = r" Another live onchain source already uses the requested label."]
    #[error(
        "onchain source label \"{}\" is already used by onchain source {owner}",
        QuotedText(label)
    )]
    LabelTaken {
        #[doc = r" The requested label."]
        label: String,
        #[doc = r" The live source that holds it."]
        owner: OnchainSourceId,
    },
    #[doc = r" Any other storage failure, unchanged."]
    #[error(transparent)]
    Storage(StorageError),
}

impl From<StorageError> for CatalogueWriteError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl EngineRead<'_> {
    #[doc = r" Reads the live onchain source `id`, naming whether it is absent or was deleted."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`CatalogueWriteError::Missing`] or [`CatalogueWriteError::Retired`] when"]
    #[doc = r" no live source has the identity, and storage errors when it cannot be read."]
    pub fn live_onchain_source(
        &self,
        id: OnchainSourceId,
    ) -> Result<OnchainSourceRecord, CatalogueWriteError> {
        if let Some(record) = self.onchain_source(id)? {
            return Ok(record);
        }
        self.require_unretired_onchain_source(id)?;
        Err(CatalogueWriteError::Missing(
            CatalogueRecord::OnchainSource(id),
        ))
    }

    #[doc = r" Rejects an onchain source identity that was deleted and so cannot be reused."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`CatalogueWriteError::Retired`] for a deleted identity and storage errors"]
    #[doc = r" when the retained tombstone cannot be read."]
    pub fn require_unretired_onchain_source(
        &self,
        id: OnchainSourceId,
    ) -> Result<(), CatalogueWriteError> {
        if self.view().retired_onchain_source_exists(id)? {
            return Err(CatalogueWriteError::Retired(
                CatalogueRecord::OnchainSource(id),
            ));
        }
        Ok(())
    }
}
