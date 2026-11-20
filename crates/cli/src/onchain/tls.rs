#![doc = "Selects onchain TLS trust when registering or updating a source."]

use std::path::Path;

use clams_engine::{LocalEngine, connections::onchain_tls_ca};
use clams_storage_sqlite::api::catalogue::{
    MAX_ONCHAIN_TLS_BYTES, OnchainSourceDefinition, OnchainSourceSettings, OnchainTls,
};

use crate::{connection::config_file, storage::CliResult};

pub(super) fn configure(
    engine: &LocalEngine,
    definition: &mut OnchainSourceDefinition,
    trust: bool,
    ca_file: Option<&Path>,
    previous: Option<&OnchainSourceSettings>,
) -> CliResult<()> {
    let target = definition.settings.target();
    let selected = if trust || ca_file.is_some() {
        engine.read()?.require_onchain_label_free(definition)?;
        if !target.starts_with("ssl://") && !target.starts_with("https://")
            || matches!(definition.settings, OnchainSourceSettings::BitcoinRpc(_))
        {
            return Err("--trust and --ca-file require ssl:// Electrum or https:// Esplora".into());
        }
        load(engine, &definition.settings, ca_file)?
    } else {
        previous
            .filter(|settings| settings.target() == target)
            .and_then(OnchainSourceSettings::tls)
            .cloned()
    };
    match &mut definition.settings {
        OnchainSourceSettings::Electrum(settings) | OnchainSourceSettings::Esplora(settings) => {
            settings.tls = selected;
        }
        OnchainSourceSettings::BitcoinRpc(_) => {}
    }
    definition.validate()?;
    Ok(())
}

fn load(
    engine: &LocalEngine,
    settings: &OnchainSourceSettings,
    ca_file: Option<&Path>,
) -> CliResult<Option<OnchainTls>> {
    let tls = match ca_file {
        Some(path) => {
            let bytes = config_file::read_bytes(path, "--ca-file", MAX_ONCHAIN_TLS_BYTES)?;
            onchain_tls_ca(&bytes)?
        }
        None => engine
            .enroll_onchain_tls(settings)
            .map_err(|error| -> Box<dyn std::error::Error> { error })?,
    };
    Ok(Some(tls))
}
