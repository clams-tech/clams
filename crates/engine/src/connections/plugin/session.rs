#![doc = r" One plugin connection's sync: re-maps stored records under a new mapping version, then pages the plugin into one checkpoint per page."]

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use clams_plugin_host::{
    CatalogueAsset, Credential, License, PageRequest, Plugin, PluginError, SyncMode,
};
use clams_storage_sqlite::api::catalogue::AssetCursor;
use clams_storage_sqlite::api::{PageLimit, StorageError};
use clams_storage_sqlite::{PLUGIN_STREAM, StoredPluginRecord};

use crate::Engine;
use crate::connections::SyncStop;
use crate::connections::full_resync::FullResync;

#[doc = r" What one plugin connection's sync did, kept as it goes so a stopped or failed sync reports it."]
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
    plugin: &'p mut Plugin,
    credential: Credential,
    license: Option<License>,
    assets: BTreeMap<String, CatalogueAsset>,
}

fn catalogue_assets(engine: &Engine) -> Result<BTreeMap<String, CatalogueAsset>, StorageError> {
    let read = engine.read()?;
    let mut assets = BTreeMap::new();
    let mut cursor: Option<AssetCursor> = None;
    loop {
        let page = read.assets(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            let asset = CatalogueAsset {
                id: record.definition.id,
                precision: record.definition.precision,
            };
            assets.insert(record.definition.code, asset);
        }
        let Some(next) = page.next else {
            return Ok(assets);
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
    #[doc = r" Opens the sync of `connection_id` through `plugin` with the stored `secret` and the stored"]
    #[doc = r" `license`, which every page receives."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the asset catalogue cannot be read."]
    pub(crate) fn open(
        engine: &Engine,
        connection_id: ConnectionId,
        (plugin, license): (&'p mut Plugin, Option<License>),
        secret: Vec<u8>,
    ) -> Result<Self, PluginSyncError> {
        Ok(Self {
            connection_id,
            plugin,
            credential: Credential::new(secret),
            license,
            assets: catalogue_assets(engine)?,
        })
    }

    fn remap_record(
        &mut self,
        stored: &StoredPluginRecord,
    ) -> Result<
        Option<clams_journal::transfer::managed_balance::ManagedBalanceActivity>,
        PluginSyncError,
    > {
        let assets = &self.assets;
        Ok(self.plugin.remap(
            &stored.provider_id,
            &stored.record,
            self.connection_id,
            &|code: &str| assets.get(code).copied(),
        )?)
    }

    #[doc = r" Re-maps, in one commit, every stored record whose mapping version is not the plugin's"]
    #[doc = r" current one, from the stored provider bytes alone; returns how many were re-mapped."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the plugin's or storage's failure; nothing is written on error."]
    pub(crate) fn remap(&mut self, engine: &mut Engine) -> Result<usize, PluginSyncError> {
        let version = self.plugin.mapping_version()?;
        engine
            .store
            .remap_plugin_records(self.connection_id, version, |stored| {
                self.remap_record(stored)
            })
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
        loop {
            if let Some(reason) = stop() {
                return Ok(Some(reason));
            }
            let request = PageRequest {
                credential: self.credential.clone(),
                cursor: cursor.take(),
                mode: if pass.is_some() {
                    SyncMode::Full
                } else {
                    SyncMode::Incremental
                },
                now_millis: now_millis()?,
                license: self.license.clone(),
            };
            let assets = &self.assets;
            let page = self
                .plugin
                .sync_page(&request, self.connection_id, &|code: &str| {
                    assets.get(code).copied()
                })?;
            if page.full_resync_required {
                if pass.is_some() {
                    return Err(PluginSyncError::ResyncLoop {
                        plugin: self.plugin.manifest().id().clone(),
                    });
                }
                pass = Some(FullResync::begin(&engine.store)?);
                stats.full_resync = true;
                continue;
            }
            let checkpoint = page.checkpoint;
            engine.store.write_plugin_checkpoint(
                &checkpoint,
                pass.as_ref().map(|pass| pass.pass(page.done)),
            )?;
            stats.pages = stats.pages.saturating_add(1);
            stats.records = stats.records.saturating_add(checkpoint.records.len());
            if page.done {
                stats.completed = true;
                return Ok(None);
            }
            cursor = Some(checkpoint.cursor);
        }
    }
}
