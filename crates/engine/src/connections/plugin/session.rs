#![doc = r" One plugin connection's sync: re-maps stored records under a new mapping version, then pages the plugin into one checkpoint per page."]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use clams_journal::plugin::PluginId;
use clams_ledger::{AssetId, ConnectionId};
use clams_plugin_host::{
    CallControl, CatalogueAsset, ConnectorInput, Credential, License, Page, PageRequest, Plugin,
    PluginError, RemapBatch, SyncMode, UserEndpoint,
};
use clams_rates::SUPPORTED_FIAT_CODES;
use clams_storage_sqlite::api::catalogue::{
    AssetCursor, AssetDefinition, AssetReference, CatalogueChangeSet, CatalogueMutation,
};
use clams_storage_sqlite::api::{PageLimit, StorageError};
use clams_storage_sqlite::{PLUGIN_STREAM, RemapAction, StoredPluginRecord};
use uuid::Uuid;

use crate::Engine;
use crate::connections::SyncStop;
use crate::connections::full_resync::FullResync;

#[doc = r" What one plugin connection's sync did, kept as it goes so a stopped or failed sync reports it."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PluginSyncStats {
    #[doc = r" Pages the plugin returned and the sync committed."]
    pub pages: usize,
    #[doc = r" Provider records those pages carried."]
    pub records: usize,
    #[doc = r" Stored records re-mapped under the plugin's new mapping version before paging."]
    pub remapped: usize,
    #[doc = r" The sync paged the provider's full history, by request or because the plugin asked."]
    pub full_resync: bool,
    #[doc = r" The plugin reported its last page and that page committed."]
    pub completed: bool,
}

#[doc = r" Why a plugin connection's sync stopped with an error."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum PluginSyncError {
    #[doc = r" The plugin failed, broke a bound or the sandbox, or returned invalid output."]
    #[error(transparent)]
    Plugin(#[from] PluginError),
    #[doc = r" A read or checkpoint failed; nothing of the failed page was stored."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = r" The plugin asked for a full resync while already paging in full."]
    #[error(
        "plugin {plugin} asked for a full resync during a full resync; the sync was stopped, report this to the plugin's publisher"
    )]
    ResyncLoop {
        #[doc = r" The plugin."]
        plugin: PluginId,
    },
    #[doc = r" The system clock reads before the Unix epoch or beyond what a plugin can be told."]
    #[error("the system clock cannot be read as Unix milliseconds; correct the system time")]
    Clock,
}

#[doc = r" One plugin connection's sync through its loaded plugin, with the credential, the license its"]
#[doc = r" manifest needs, and the catalogue assets the plugin's output is priced against."]
pub(crate) struct PluginSession<'p> {
    connection_id: ConnectionId,
    plugin: &'p Plugin,
    credential: Credential,
    input: ConnectorInput,
    endpoint: Option<UserEndpoint>,
    license: Option<License>,
    assets: KnownAssets,
}

#[doc = r" Live catalogue assets indexed by code, plus fiat codes already claimed as references."]
struct KnownAssets {
    by_code: BTreeMap<String, CatalogueAsset>,
    fiat_references: BTreeSet<String>,
}

#[doc = r" Missing supported fiat assets staged while validating one sync page, committed only if the page validates."]
#[derive(Default)]
struct StagedFiats {
    definitions: BTreeMap<String, AssetDefinition>,
    error: Option<StorageError>,
}

impl StagedFiats {
    fn resolve(&mut self, known: &KnownAssets, code: &str) -> Option<CatalogueAsset> {
        if let Some(asset) = known.by_code.get(code) {
            return Some(*asset);
        }
        if let Some(definition) = self.definitions.get(code) {
            return Some(CatalogueAsset::new(definition.id, definition.precision));
        }
        if self.error.is_some()
            || known.fiat_references.contains(code)
            || !SUPPORTED_FIAT_CODES.contains(&code)
        {
            return None;
        }
        match new_fiat_definition(code) {
            Ok(definition) => {
                let asset = CatalogueAsset::new(definition.id, definition.precision);
                self.definitions.insert(code.to_owned(), definition);
                Some(asset)
            }
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    fn finish(self) -> Result<Vec<AssetDefinition>, StorageError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        Ok(self.definitions.into_values().collect())
    }
}

fn new_fiat_definition(code: &str) -> Result<AssetDefinition, StorageError> {
    let id = AssetId::try_from_bytes(Uuid::new_v4().into_bytes())
        .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
    AssetDefinition::reporting_fiat(id, code)
}

fn catalogue_assets(engine: &Engine) -> Result<KnownAssets, StorageError> {
    let read = engine.read()?;
    let mut by_code = BTreeMap::new();
    let mut fiat_references = BTreeSet::new();
    let mut cursor: Option<AssetCursor> = None;
    loop {
        let page = read.assets(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            let definition = record.definition;
            for reference in definition.reference.iter().chain(definition.aliases.iter()) {
                if let AssetReference::Fiat { code } = reference {
                    fiat_references.insert(code.clone());
                }
            }
            let asset = CatalogueAsset::new(definition.id, definition.precision);
            by_code.insert(definition.code, asset);
        }
        let Some(next) = page.next else {
            return Ok(KnownAssets {
                by_code,
                fiat_references,
            });
        };
        cursor = Some(next);
    }
}

fn now_millis() -> Result<i64, PluginSyncError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .or(Err(PluginSyncError::Clock))?;
    i64::try_from(elapsed.as_millis()).or(Err(PluginSyncError::Clock))
}

impl<'p> PluginSession<'p> {
    #[doc = r" Opens the sync of `connection_id` through `plugin` with the stored `secret`, the stored"]
    #[doc = r" `license` and the connection's endpoint and options in `input`, which every page receives."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the asset catalogue cannot be read."]
    pub(crate) fn open(
        engine: &Engine,
        connection_id: ConnectionId,
        (plugin, license): (&'p Plugin, Option<License>),
        secret: Vec<u8>,
        (input, endpoint): (ConnectorInput, Option<UserEndpoint>),
    ) -> Result<Self, PluginSyncError> {
        Ok(Self {
            connection_id,
            plugin,
            credential: Credential::new(secret),
            input,
            endpoint,
            license,
            assets: catalogue_assets(engine)?,
        })
    }

    fn remap_page(
        &self,
        page: &[StoredPluginRecord],
        mapping_version: u32,
        control: &CallControl,
    ) -> Result<Vec<RemapAction>, PluginSyncError> {
        let assets = &self.assets.by_code;
        let records: Vec<(&str, &[u8])> = page
            .iter()
            .map(|stored| (stored.provider_id.as_str(), stored.record.as_slice()))
            .collect();
        let batch = RemapBatch::new(&records, mapping_version, self.connection_id)
            .with_endpoint(self.input.endpoint.as_deref())
            .with_options(&self.input.options);
        let outcomes = self.plugin.remap_batch_with(
            &batch,
            &|code: &str| assets.get(code).copied(),
            control,
        )?;
        Ok(outcomes
            .into_iter()
            .map(|outcome| {
                outcome
                    .into_plugin_outcome()
                    .map_or(RemapAction::Delete, |plugin_outcome| {
                        RemapAction::Outcome(Box::new(plugin_outcome))
                    })
            })
            .collect())
    }

    #[doc = r" Re-maps, one bounded page transaction at a time, every stored record whose mapping"]
    #[doc = r" version is not the plugin's current one, from the stored provider bytes alone."]
    #[doc = r" Returns `(remapped, stop)` when interrupted cleanly by cancellation or deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the plugin's or storage's failure; the failing page writes nothing."]
    pub(crate) fn remap(
        &mut self,
        engine: &mut Engine,
        stop: &dyn Fn() -> Option<SyncStop>,
        control: &CallControl,
    ) -> Result<(usize, Option<SyncStop>), PluginSyncError> {
        if let Some(reason) = stop() {
            return Ok((0, Some(reason)));
        }
        let version = self.plugin.mapping_version()?;
        match engine
            .store
            .remap_plugin_records(self.connection_id, version, |page| {
                self.remap_page(page, version, control)
            }) {
            Ok(remapped) => Ok((remapped, None)),
            Err(PluginSyncError::Plugin(PluginError::Cancelled { .. })) => {
                Ok((0, Some(SyncStop::Cancelled)))
            }
            Err(PluginSyncError::Plugin(PluginError::WallTime { .. })) if stop().is_some() => {
                Ok((0, stop()))
            }
            Err(error) => Err(error),
        }
    }

    fn fetch_page(
        &self,
        request: &PageRequest,
        control: &CallControl,
    ) -> Result<(Page, Vec<AssetDefinition>), PluginSyncError> {
        let staged = RefCell::new(StagedFiats::default());
        let result = self.plugin.sync_page_with(
            request,
            self.endpoint.as_ref(),
            self.connection_id,
            &|code: &str| staged.borrow_mut().resolve(&self.assets, code),
            control,
        );
        let fiats = staged.into_inner().finish()?;
        let page = result?;
        Ok((page, fiats))
    }

    fn register_fiats(
        &mut self,
        engine: &mut Engine,
        definitions: Vec<AssetDefinition>,
    ) -> Result<(), StorageError> {
        if definitions.is_empty() {
            return Ok(());
        }
        let changes = definitions
            .iter()
            .cloned()
            .map(|definition| CatalogueMutation::PutAsset { definition })
            .collect();
        engine.apply_catalogue(&CatalogueChangeSet { changes })?;
        for definition in definitions {
            let asset = CatalogueAsset::new(definition.id, definition.precision);
            self.assets.fiat_references.insert(definition.code.clone());
            self.assets.by_code.insert(definition.code, asset);
        }
        Ok(())
    }

    #[doc = r" Pages the plugin from the stored cursor, or from the start when `full`, committing each page"]
    #[doc = r" as one checkpoint, until the plugin is done or `stop` reports a reason, which it returns."]
    #[doc = r""]
    #[doc = r" A plugin that reports its cursor unusable restarts the sync in full. A full sync keeps the"]
    #[doc = r" stored cursor until its last page, which removes every record the pass did not return."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the plugin's, the clock's or storage's failure; committed pages stay committed."]
    pub(crate) fn sync(
        &mut self,
        engine: &mut Engine,
        full: bool,
        stop: &dyn Fn() -> Option<SyncStop>,
        control: &CallControl,
        stats: &mut PluginSyncStats,
    ) -> Result<Option<SyncStop>, PluginSyncError> {
        let mut pass = full.then(|| FullResync::begin(&engine.store)).transpose()?;
        stats.full_resync = full;
        let mut cursor = if full {
            None
        } else {
            engine
                .store
                .source_cursor(self.connection_id, PLUGIN_STREAM)?
        };
        let mut session_state: Option<Vec<u8>> = None;
        loop {
            if let Some(reason) = stop() {
                return Ok(Some(reason));
            }
            let mode = if pass.is_some() {
                SyncMode::Full
            } else {
                SyncMode::Incremental
            };
            let now_ms = now_millis()?;
            let request = PageRequest::new(self.credential.clone(), mode, now_ms)
                .with_cursor(cursor.take())
                .with_session_state(session_state.take())
                .with_options(self.input.options.clone())
                .with_license(self.license.clone());
            let (page, new_fiats) = match self.fetch_page(&request, control) {
                Ok(fetched) => fetched,
                Err(PluginSyncError::Plugin(PluginError::Cancelled { .. })) => {
                    return Ok(Some(SyncStop::Cancelled));
                }
                Err(PluginSyncError::Plugin(PluginError::WallTime { .. })) if stop().is_some() => {
                    return Ok(stop());
                }
                Err(error) => return Err(error),
            };
            if page.full_resync_required {
                if pass.is_some() {
                    return Err(PluginSyncError::ResyncLoop {
                        plugin: self.plugin.manifest().id().clone(),
                    });
                }
                pass = Some(FullResync::begin(&engine.store)?);
                stats.full_resync = true;
                session_state = page.session_state;
                continue;
            }
            self.register_fiats(engine, new_fiats)?;
            let completed_at = page
                .done
                .then(|| u64::try_from(now_ms / 1000).or(Err(PluginSyncError::Clock)))
                .transpose()?;
            let checkpoint = page.checkpoint;
            engine.store.write_plugin_checkpoint_with_secret(
                &checkpoint,
                &page.deleted,
                pass.as_ref().map(|pass| pass.pass(page.done)),
                page.updated_credential.as_ref().map(Credential::as_bytes),
                completed_at,
            )?;
            if let Some(rotated) = page.updated_credential {
                self.credential = rotated;
            }
            session_state = page.session_state;
            stats.pages = stats.pages.saturating_add(1);
            stats.records = stats
                .records
                .saturating_add(checkpoint.records.len().saturating_add(page.deleted.len()));
            if page.done {
                stats.completed = true;
                return Ok(None);
            }
            cursor = Some(checkpoint.cursor);
        }
    }
}
