#![doc = r" Deletes one catalogue asset; storage rejects it inside the write while anything still uses it."]

use clams_ledger::{AssetId, Revision};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::{CatalogueChangeSet, CatalogueMutation};

use crate::{CatalogueCommit, Engine};

impl Engine {
    #[doc = r" Deletes one live asset definition, or under [`CatalogueCommit::Preview`] validates the deletion without"]
    #[doc = r" storing it, and returns the root revision committed or that would commit."]
    #[doc = r""]
    #[doc = r" Storage checks every user of the asset in the same transaction that deletes it, so another"]
    #[doc = r" process cannot add a reference between the check and the delete."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`StorageError::AssetInUse`] naming the first user found, and storage errors for an absent"]
    #[doc = r" asset, the reporting currency or backend failures."]
    pub fn delete_asset(
        &mut self,
        id: AssetId,
        commit: CatalogueCommit,
    ) -> Result<Revision, StorageError> {
        let changes = CatalogueChangeSet {
            changes: vec![CatalogueMutation::DeleteAsset { id }],
        };
        match commit {
            CatalogueCommit::Apply => self.apply_catalogue(&changes),
            CatalogueCommit::Preview => self.preview_catalogue(&changes),
        }
    }
}
