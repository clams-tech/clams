#![doc = r" Reading Core Lightning settings files."]

use std::path::Path;

use clams_engine::LocalEngine;
use clams_storage_sqlite::api::catalogue::{CoreLnConnectionConfiguration, CoreLnTransport};
use serde::Deserialize;

use crate::storage::CliResult;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    transport: CoreLnTransport,
    #[serde(default)]
    onchain_source_id: Option<String>,
    endpoint: String,
    node_id: bitcoin::secp256k1::PublicKey,
    network: bitcoin::Network,
}

pub(super) fn read(engine: &LocalEngine, path: &Path) -> CliResult<CoreLnConnectionConfiguration> {
    let value: SettingsFile = super::super::config_file::read(path, "core-ln", "Core Lightning")?;
    Ok(CoreLnConnectionConfiguration {
        transport: value.transport,
        onchain_source_id: super::super::config_file::node_source_id(
            engine,
            value.onchain_source_id.as_deref(),
            "onchain_source_id",
            "onchain_source_id in the settings",
        )?,
        endpoint: value.endpoint,
        node_id: value.node_id,
        network: value.network,
    })
}
