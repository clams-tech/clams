#![doc = r" Batched offline record remapping: reuses one Wasm instance per chunk of stored records instead of instantiating per record."]

use clams_journal::plugin::PluginOutcome;
use clams_ledger::ConnectionId;

use super::Plugin;
use crate::error::PluginError;
use crate::output::CatalogueAsset;
use crate::sandbox::CallControl;
use crate::wit;

#[doc = r" Records remapped in one Wasm instance before resetting linear memory for the next chunk."]
const REMAP_INSTANCE_BATCH: usize = 256;

type RemapResult = (Result<wit::Outcome, String>,);

impl Plugin {
    #[doc = r" Re-maps one stored provider record with the plugin's current mapping."]
    #[doc = r""]
    #[doc = r" Returns the record's current accounting outcome."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::sync_page`] does."]
    pub fn remap(
        &mut self,
        provider_id: &str,
        record: &[u8],
        connection: ConnectionId,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
    ) -> Result<PluginOutcome, PluginError> {
        let version = self.mapping_version()?;
        let mut outcomes = self.remap_batch_with(
            &[(provider_id, record)],
            version,
            connection,
            assets,
            &CallControl::default(),
        )?;
        outcomes.pop().ok_or_else(|| PluginError::Interface {
            plugin: self.plugin().clone(),
            message: "remap produced no outcome".to_owned(),
        })
    }

    #[doc = r" Re-maps a page of stored provider records, reusing one Wasm instance per chunk of"]
    #[doc = r" records instead of instantiating per record, and respecting `control`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] on cancellation, sandbox failure, plugin error or invalid output."]
    pub fn remap_batch_with(
        &mut self,
        records: &[(&str, &[u8])],
        mapping_version: u32,
        connection: ConnectionId,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
        control: &CallControl,
    ) -> Result<Vec<PluginOutcome>, PluginError> {
        let validation = self.validation(connection, mapping_version, assets, &[]);
        let mut outcomes = Vec::with_capacity(records.len());
        for chunk in records.chunks(REMAP_INSTANCE_BATCH) {
            let mapped = self.remap_chunk(chunk, control)?;
            for ((provider_id, _), raw) in chunk.iter().zip(mapped) {
                let raw = raw.map_err(|message| self.failed(&message, &[]))?;
                outcomes.push(validation.outcome(provider_id, raw)?);
            }
        }
        Ok(outcomes)
    }

    fn remap_chunk(
        &self,
        chunk: &[(&str, &[u8])],
        control: &CallControl,
    ) -> Result<Vec<Result<wit::Outcome, String>>, PluginError> {
        self.runner.run_with(control, |store, instance| {
            let mut results = Vec::with_capacity(chunk.len());
            let function = instance
                .get_typed_func::<(String, Vec<u8>), RemapResult>(&mut *store, &self.exports.remap)
                .map_err(|error| PluginError::Interface {
                    plugin: self.plugin().clone(),
                    message: error.to_string(),
                })?;
            for &(provider_id, record) in chunk {
                let (outcome,) = function
                    .call(&mut *store, (provider_id.to_owned(), record.to_vec()))
                    .map_err(|error| self.runner.stopped(store, &error))?;
                results.push(outcome);
            }
            Ok(results)
        })
    }
}
