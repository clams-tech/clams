#![doc = r" Batched offline record remapping: reuses one Wasm instance per chunk of stored records instead of instantiating per record."]

use clams_ledger::ConnectionId;

use super::{Plugin, secret_slices};
use crate::error::PluginError;
use crate::manifest::PluginOption;
use crate::output::{CatalogueAsset, Outcome};
use crate::sandbox::CallControl;
use crate::wit;

#[doc = r" Records remapped in one Wasm instance before resetting linear memory for the next chunk."]
const REMAP_INSTANCE_BATCH: usize = 256;

type RemapResult = (Result<wit::Outcome, wit::PluginError>,);
type RemapParams = (String, Vec<u8>, Option<String>, Vec<wit::PluginOption>);
type RemapChunk = (Vec<Result<wit::Outcome, wit::PluginError>>, Vec<Vec<u8>>);

#[doc = r" Stored provider records and connection metadata for one offline [`Plugin::remap_batch_with`] call."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct RemapBatch<'a> {
    #[doc = r" `(provider_id, record)` pairs to re-map."]
    pub records: &'a [(&'a str, &'a [u8])],
    #[doc = r" Optional user-configured endpoint when the manifest sets `user_endpoint = true`."]
    pub endpoint: Option<&'a str>,
    #[doc = r" Resolved connection options."]
    pub options: &'a [PluginOption],
    #[doc = r" Current plugin mapping version."]
    pub mapping_version: u32,
    #[doc = r" Connection that owns the stored records."]
    pub connection: ConnectionId,
}

impl<'a> RemapBatch<'a> {
    #[doc = r" Constructs a remap batch for `records` owned by `connection` at `mapping_version`."]
    #[must_use]
    pub const fn new(
        records: &'a [(&'a str, &'a [u8])],
        mapping_version: u32,
        connection: ConnectionId,
    ) -> Self {
        Self {
            records,
            endpoint: None,
            options: &[],
            mapping_version,
            connection,
        }
    }

    #[doc = r" Attaches the connection's configured endpoint URL."]
    #[must_use]
    pub const fn with_endpoint(mut self, endpoint: Option<&'a str>) -> Self {
        self.endpoint = endpoint;
        self
    }

    #[doc = r" Attaches the resolved connection options."]
    #[must_use]
    pub const fn with_options(mut self, options: &'a [PluginOption]) -> Self {
        self.options = options;
        self
    }
}

impl Plugin {
    #[doc = r" Re-maps one stored provider record with the plugin's current mapping."]
    #[doc = r""]
    #[doc = r" Returns the record's current accounting outcome."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::sync_page`] does."]
    pub fn remap(
        &self,
        provider_id: &str,
        record: &[u8],
        endpoint: Option<&str>,
        options: &[PluginOption],
        connection: ConnectionId,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
    ) -> Result<Outcome, PluginError> {
        let version = self.mapping_version()?;
        let records = [(provider_id, record)];
        let batch = RemapBatch::new(&records, version, connection)
            .with_endpoint(endpoint)
            .with_options(options);
        let mut outcomes = self.remap_batch_with(&batch, assets, &CallControl::default())?;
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
        &self,
        batch: &RemapBatch<'_>,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
        control: &CallControl,
    ) -> Result<Vec<Outcome>, PluginError> {
        if batch.endpoint.is_some() && !self.manifest.user_endpoint() {
            return Err(PluginError::Load {
                plugin: self.plugin().clone(),
                message: "the manifest does not set user_endpoint = true, so the plugin reaches only its approved origins".to_owned(),
            });
        }
        let mut outcomes = Vec::with_capacity(batch.records.len());
        for chunk in batch.records.chunks(REMAP_INSTANCE_BATCH) {
            let (mapped, secrets) =
                self.remap_chunk(chunk, batch.endpoint, batch.options, control)?;
            let secret_slices = secret_slices(&secrets);
            let validation = self.validation(
                batch.connection,
                batch.mapping_version,
                assets,
                &secret_slices,
            );
            for ((provider_id, _), raw) in chunk.iter().zip(mapped) {
                let raw = raw.map_err(|error| self.plugin_error(error, &secret_slices))?;
                outcomes.push(validation.outcome(provider_id, raw)?);
            }
        }
        Ok(outcomes)
    }

    fn remap_chunk(
        &self,
        chunk: &[(&str, &[u8])],
        endpoint: Option<&str>,
        options: &[PluginOption],
        control: &CallControl,
    ) -> Result<RemapChunk, PluginError> {
        self.runner.run_with(control, &[], |store, instance| {
            let mut results = Vec::with_capacity(chunk.len());
            let function = instance
                .get_typed_func::<RemapParams, RemapResult>(&mut *store, &self.exports.remap)
                .map_err(|error| PluginError::Interface {
                    plugin: self.plugin().clone(),
                    message: error.to_string(),
                })?;
            for &(provider_id, record) in chunk {
                let (outcome,) = function
                    .call(
                        &mut *store,
                        (
                            provider_id.to_owned(),
                            record.to_vec(),
                            endpoint.map(str::to_owned),
                            wit::lower_options(options),
                        ),
                    )
                    .map_err(|error| self.runner.stopped(store, &error))?;
                results.push(outcome);
            }
            Ok(results)
        })
    }
}
