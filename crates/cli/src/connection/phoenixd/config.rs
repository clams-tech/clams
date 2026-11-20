#![doc = r" Reading Phoenixd settings files."]

use std::path::Path;

use clams_storage_sqlite::api::catalogue::PhoenixdConnectionConfiguration;

use crate::storage::CliResult;

pub(super) fn read(path: &Path) -> CliResult<PhoenixdConnectionConfiguration> {
    super::super::config_file::read(path, "phoenixd", "Phoenixd")
}
