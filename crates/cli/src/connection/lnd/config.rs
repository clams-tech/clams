#![doc = r" Reading LND settings files."]

use std::path::Path;

use clams_storage_sqlite::api::catalogue::{
    LndConnectionConfiguration, LndSyncProfile, LndTransport,
};
use serde::Deserialize;

use crate::storage::CliResult;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    #[serde(default = "settlement_history")]
    profile: LndSyncProfile,
    transport: LndTransport,
    #[serde(default)]
    onchain_source_id: Option<String>,
    endpoint: String,
    node_id: bitcoin::secp256k1::PublicKey,
    network: bitcoin::Network,
}

pub(super) fn read(path: &Path) -> CliResult<LndConnectionConfiguration> {
    let value: SettingsFile = super::super::config_file::read(path, "lnd", "LND")?;
    Ok(LndConnectionConfiguration {
        profile: value.profile,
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

const fn settlement_history() -> LndSyncProfile {
    LndSyncProfile::SettlementHistory
}
