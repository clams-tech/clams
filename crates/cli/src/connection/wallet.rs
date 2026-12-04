#![doc = r" Xpub and descriptor wallet connection update and status."]

use clams_engine::api::{
    ConnectionKind,
    catalogue::{OnchainChain, SuppliedDescriptorConfiguration, SuppliedXpubConfiguration},
};
use clams_engine::{Engine, connections::ConnectionSetup};
use clams_ledger::ConnectionId;

use super::configure::{
    Configured, ConfiguredStatus, configured_status_json, read_configured_status,
};
use crate::storage::CliResult;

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

pub(super) fn setup(
    kind: WalletKind,
    engine: &Engine,
    config: &std::path::Path,
) -> CliResult<ConnectionSetup> {
    Ok(match kind {
        WalletKind::Xpub => {
            let supplied: SuppliedXpubConfiguration =
                super::config_file::read(config, kind.label(), kind.label())?;
            let source_id = super::config_file::settings_source_id(
                engine,
                supplied.source_id.as_deref(),
                OnchainChain::Bitcoin,
            )?;
            ConnectionSetup::XPub(supplied.with_source(source_id))
        }
        WalletKind::Descriptor => {
            let supplied: SuppliedDescriptorConfiguration =
                super::config_file::read(config, kind.label(), kind.label())?;
            let source_id = super::config_file::settings_source_id(
                engine,
                supplied.source_id.as_deref(),
                OnchainChain::Bitcoin,
            )?;
            ConnectionSetup::Descriptor(supplied.with_source(source_id))
        }
    })
}

pub(super) fn configured(
    kind: WalletKind,
    engine: &Engine,
    connection: ConnectionId,
) -> CliResult<Configured> {
    let status = read_status(engine, connection, kind)?;
    Ok(Configured {
        message: format!(
            "Configured {} connection {} at revision {}; ready to sync",
            kind.label(),
            connection,
            status.configuration_revision.0,
        ),
        status: configured_status_json(&status),
        extras: Vec::new(),
    })
}

fn read_status(
    engine: &Engine,
    connection: ConnectionId,
    kind: WalletKind,
) -> CliResult<ConfiguredStatus> {
    read_configured_status(engine, connection, kind.kind())
}
