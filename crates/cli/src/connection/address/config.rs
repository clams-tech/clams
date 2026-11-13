#![doc = r" Reading address settings files."]

use std::path::Path;

use clams_storage_sqlite::api::catalogue::AddressConnectionConfiguration;
use serde::Deserialize;

use crate::storage::CliResult;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    network: bitcoin::Network,
    addresses: Vec<String>,
    source_id: String,
}

pub(super) fn read(path: &Path) -> CliResult<AddressConnectionConfiguration> {
    let value: SettingsFile = super::super::config_file::read(path, "Address")?;
    Ok(AddressConnectionConfiguration {
        network: value.network,
        addresses: value.addresses,
        source_id: super::super::config_file::onchain_source_id(&value.source_id, "source_id")?,
    })
}
