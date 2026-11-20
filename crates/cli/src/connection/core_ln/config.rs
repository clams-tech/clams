#![doc = r" Reading Core Lightning settings files."]

use std::path::Path;

use clams_storage_sqlite::api::catalogue::{
    CoreLnConnectionConfiguration, CoreLnSyncProfile, CoreLnTransport,
};
use serde::Deserialize;

use crate::storage::CliResult;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    sync_profile: CoreLnSyncProfile,
    transport: CoreLnTransport,
    #[serde(default)]
    onchain_source_id: Option<String>,
    endpoint: String,
    node_id: bitcoin::secp256k1::PublicKey,
    network: bitcoin::Network,
}

pub(super) fn read(path: &Path) -> CliResult<CoreLnConnectionConfiguration> {
    let value: SettingsFile = super::super::config_file::read(path, "core-ln", "Core Lightning")?;
    Ok(CoreLnConnectionConfiguration {
        sync_profile: value.sync_profile,
        transport: value.transport,
        onchain_source_id: value
            .onchain_source_id
            .map(|source| {
                super::super::config_file::onchain_source_id(&source, "onchain_source_id")
            })
            .transpose()?,
        endpoint: value.endpoint,
        node_id: value.node_id,
        network: value.network,
    })
}
