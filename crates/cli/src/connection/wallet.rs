#![doc = r" Xpub and descriptor wallet connection configure and status."]

use clams_engine::{
    LocalEngine,
    connections::{ConfigureDescriptorConnectionRequest, ConfigureXpubConnectionRequest},
};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{
    OnchainChain, SuppliedDescriptorConfiguration, SuppliedXpubConfiguration,
};
use serde_json::Value;

use super::configure::{
    Configured, ConfiguredStatus, configure_family, configured_status_json, read_configured_status,
};
use crate::storage::{CliResult, Output};

#[derive(Clone, Copy)]
pub(super) enum WalletKind {
    Xpub,
    Descriptor,
}

impl WalletKind {
    const fn kind(self) -> ConnectionKind {
        match self {
            Self::Xpub => ConnectionKind::XPub,
            Self::Descriptor => ConnectionKind::Descriptor,
        }
    }

    const fn label(self) -> &'static str {
        self.kind().as_str()
    }
}

pub(super) fn configure(
    kind: WalletKind,
    engine: &mut LocalEngine,
    connection: ConnectionId,
    config: &std::path::Path,
) -> CliResult<Output> {
    configure_family(
        engine,
        connection,
        (),
        |engine, connection, ()| -> CliResult<Value> {
            let receipt = match kind {
                WalletKind::Xpub => {
                    let supplied: SuppliedXpubConfiguration =
                        super::config_file::read(config, kind.label())?;
                    let source_id = super::config_file::settings_source_id(
                        engine,
                        supplied.source_id.as_deref(),
                        OnchainChain::Bitcoin,
                    )?;
                    serde_json::to_value(engine.configure_xpub_connection(
                        &ConfigureXpubConnectionRequest {
                            connection_id: connection,
                            configuration: supplied.with_source(source_id),
                        },
                    )?)?
                }
                WalletKind::Descriptor => {
                    let supplied: SuppliedDescriptorConfiguration =
                        super::config_file::read(config, kind.label())?;
                    let source_id = super::config_file::settings_source_id(
                        engine,
                        supplied.source_id.as_deref(),
                        OnchainChain::Bitcoin,
                    )?;
                    serde_json::to_value(engine.configure_descriptor_connection(
                        &ConfigureDescriptorConnectionRequest {
                            connection_id: connection,
                            configuration: supplied.with_source(source_id),
                        },
                    )?)?
                }
            };
            Ok(receipt)
        },
        |engine, connection| read_status(engine, connection, kind),
        |status, connection| Configured {
            message: format!(
                "Configured {} connection {} at revision {}; ready to sync",
                kind.label(),
                connection,
                status.configuration_revision.0,
            ),
            status: configured_status_json(status),
            extras: Vec::new(),
        },
    )
}

fn read_status(
    engine: &LocalEngine,
    connection: ConnectionId,
    kind: WalletKind,
) -> CliResult<ConfiguredStatus> {
    read_configured_status(engine, connection, kind.kind())
}
