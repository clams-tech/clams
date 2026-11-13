#![doc = r" Application catalogue operations retaining the engine root lease."]
use crate::{Engine, EngineRead};
use clams_ledger::Revision;
use clams_ledger::{AccountId, AssetId, ConnectionId, OnchainSourceId};
use clams_storage_sqlite::api::catalogue::{
    AccountCursor, AccountRecord, AssetCursor, AssetRecord, AssetReference, CatalogueChangeSet,
    CatalogueMutation, ConnectionConfigurationRecord, MetadataOwnership, MetadataTarget,
    OnchainSourceCursor, OnchainSourceDefinition, OnchainSourceRecord,
};
use clams_storage_sqlite::api::{Page, PageLimit, StorageError};
impl Engine {
    #[doc = r" Atomically persists validated catalogue changes and returns the new root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid catalogue definitions, absent delete targets, and backend errors."]
    pub fn apply_catalogue(
        &mut self,
        changes: &CatalogueChangeSet,
    ) -> Result<Revision, StorageError> {
        self.store.apply_catalogue(changes)
    }
    #[doc = r" Validates catalogue changes exactly as `apply_catalogue` would, without persisting them."]
    #[doc = r""]
    #[doc = r" Returns the revision the apply would return now. See the storage contract for"]
    #[doc = r" `preview_catalogue`: nothing is written, and a later apply can differ if another"]
    #[doc = r" writer commits first."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors `apply_catalogue` would return, and backend errors."]
    pub fn preview_catalogue(
        &mut self,
        changes: &CatalogueChangeSet,
    ) -> Result<Revision, StorageError> {
        self.store.preview_catalogue(changes)
    }

    #[doc = r" Stores, or under [`CatalogueCommit::Preview`] validates without storing, one onchain source definition."]
    #[doc = r""]
    #[doc = r" Returns the root revision the write committed or would commit and whether it changes"]
    #[doc = r" the catalogue. A definition equal to the stored live source stages nothing and returns"]
    #[doc = r" the current root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors `apply_catalogue` would return for the definition, and backend errors."]
    pub fn put_onchain_source(
        &mut self,
        definition: &OnchainSourceDefinition,
        commit: CatalogueCommit,
    ) -> Result<(Revision, bool), StorageError> {
        let read = self.read()?;
        if read
            .onchain_source(definition.id)?
            .is_some_and(|stored| stored.definition == *definition)
        {
            return Ok((read.root_info()?.data_revision, false));
        }
        drop(read);
        let changes = CatalogueChangeSet {
            changes: vec![CatalogueMutation::PutOnchainSource {
                definition: definition.clone(),
            }],
        };
        let revision = match commit {
            CatalogueCommit::Apply => self.apply_catalogue(&changes)?,
            CatalogueCommit::Preview => self.preview_catalogue(&changes)?,
        };
        Ok((revision, true))
    }
}

#[doc = r" Whether a single-record catalogue write commits or only previews its change."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogueCommit {
    #[doc = r" Commit the change."]
    Apply,
    #[doc = r" Validate the change exactly as an apply would, then discard it."]
    Preview,
}
impl EngineRead<'_> {
    #[doc = r" Reads one application account from this committed view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored account data or backend errors."]
    pub fn account(&self, id: AccountId) -> Result<Option<AccountRecord>, StorageError> {
        self.view().account(id)
    }
    #[doc = r" Pages accounts by application display order and stable identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid or stale cursors, page-limit, account decoding, or backend errors."]
    pub fn accounts(
        &self,
        cursor: Option<&AccountCursor>,
        limit: PageLimit,
    ) -> Result<Page<AccountRecord, AccountCursor>, StorageError> {
        self.view().accounts(cursor, limit)
    }
    #[doc = r" Reads an application asset definition."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored asset data or backend errors."]
    pub fn asset(&self, id: AssetId) -> Result<Option<AssetRecord>, StorageError> {
        self.view().asset(id)
    }
    #[doc = r" Pages assets by canonical code and stable identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid or stale cursors, page-limit, asset decoding, or backend errors."]
    pub fn assets(
        &self,
        cursor: Option<&AssetCursor>,
        limit: PageLimit,
    ) -> Result<Page<AssetRecord, AssetCursor>, StorageError> {
        self.view().assets(cursor, limit)
    }
    #[doc = r" Looks up the unique canonical asset code."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid asset code, malformed stored asset data, or backend errors."]
    pub fn asset_by_code(&self, code: &str) -> Result<Option<AssetRecord>, StorageError> {
        self.view().asset_by_code(code)
    }
    #[doc = r" Resolves either a primary asset reference or an exact alias."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid reference, malformed stored asset data, or backend errors."]
    pub fn asset_by_reference(
        &self,
        reference: &AssetReference,
    ) -> Result<Option<AssetRecord>, StorageError> {
        self.view().asset_by_reference(reference)
    }
    #[doc = r" Reads configuration and successful-sync state independently of checkpoints."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored configuration data or backend errors."]
    pub fn connection_configuration(
        &self,
        id: ConnectionId,
    ) -> Result<Option<ConnectionConfigurationRecord>, StorageError> {
        self.view().connection_configuration(id)
    }
    #[doc = r" Reads configurations preserving requested duplicates and missing positions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns batch row/byte limit, configuration decoding, or backend errors."]
    pub fn connection_configurations_batch(
        &self,
        ids: &[ConnectionId],
        limit: PageLimit,
    ) -> Result<Vec<Option<ConnectionConfigurationRecord>>, StorageError> {
        self.view().connection_configurations_batch(ids, limit)
    }
    #[doc = r" Reads all explicit shared owners for an existing metadata target."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid target identity, malformed stored ownership data, or backend errors."]
    pub fn metadata_ownership(
        &self,
        target: &MetadataTarget,
    ) -> Result<Option<MetadataOwnership>, StorageError> {
        self.view().metadata_ownership(target)
    }
    #[doc = r" Reads one onchain source from this committed view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored source data or backend errors."]
    pub fn onchain_source(
        &self,
        id: OnchainSourceId,
    ) -> Result<Option<OnchainSourceRecord>, StorageError> {
        self.view().onchain_source(id)
    }
    #[doc = "Reads the live onchain source with this case-sensitive exact label."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns an oversized-label error, malformed stored source data, or backend errors."]
    pub fn onchain_source_by_label(
        &self,
        label: &str,
    ) -> Result<Option<OnchainSourceRecord>, StorageError> {
        self.view().onchain_source_by_label(label)
    }
    #[doc = r" Pages onchain sources by stable identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid or stale cursors, page-limit, source decoding, or backend errors."]
    pub fn onchain_sources(
        &self,
        cursor: Option<&OnchainSourceCursor>,
        limit: PageLimit,
    ) -> Result<Page<OnchainSourceRecord, OnchainSourceCursor>, StorageError> {
        self.view().onchain_sources(cursor, limit)
    }
}
