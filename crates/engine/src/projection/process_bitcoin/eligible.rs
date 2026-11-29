#![doc = r" The Bitcoin network and wallet alias an eligible owned connection contributes to a combined scope."]

use crate::{Engine, ProjectionError};
use clams_storage_sqlite::api::ConnectionKind;

#[doc = r" Returns the configured or offline-imported network and a revision-bound alias for an eligible"]
#[doc = r" owned Bitcoin wallet or Lightning node, even when that wallet has no captured history."]
pub(in crate::projection) fn eligible_wallet_scope(
    engine: &Engine,
    descriptor: &crate::connections::ConnectionDescriptor,
) -> Result<Option<(String, clams_bitcoin::archive::ArchiveSourceWallet)>, ProjectionError> {
    let configuration = descriptor.configuration.as_ref();
    if let Some(configuration) = configuration {
        configuration
            .configuration
            .validate_for_kind(descriptor.connection.kind)
            .map_err(ProjectionError::SourceStorage)?;
    }
    let settings = configuration.and_then(|record| record.configuration.settings.as_ref());
    let connection_id = descriptor.connection.id;
    let network = match (descriptor.connection.kind, settings) {
        (
            ConnectionKind::Descriptor,
            Some(clams_storage_sqlite::api::catalogue::ConnectionSettings::BitcoinDescriptor(
                settings,
            )),
        ) => Some(settings.network),
        (
            ConnectionKind::XPub,
            Some(clams_storage_sqlite::api::catalogue::ConnectionSettings::BitcoinXpub(settings)),
        ) => Some(settings.network),
        (
            ConnectionKind::Address,
            Some(clams_storage_sqlite::api::catalogue::ConnectionSettings::BitcoinAddress(
                settings,
            )),
        ) => Some(settings.network),
        (
            ConnectionKind::CoreLn,
            Some(clams_storage_sqlite::api::catalogue::ConnectionSettings::CoreLn(settings)),
        ) => Some(settings.network),
        (
            ConnectionKind::Lnd,
            Some(clams_storage_sqlite::api::catalogue::ConnectionSettings::Lnd(settings)),
        ) => Some(settings.network),
        (ConnectionKind::CoreLn | ConnectionKind::Lnd, None) => engine
            .store
            .stored_bitcoin_network(connection_id)
            .map_err(ProjectionError::SourceStorage)?,
        _ => None,
    };
    let Some(network) = network else {
        return Ok(None);
    };
    let revision = configuration.map_or(0, |record| record.revision.0);
    let source = format!("clams:eligible-bitcoin-wallet:v1:{connection_id}:{revision}");
    Ok(Some((
        network.to_string(),
        clams_bitcoin::archive::ArchiveSourceWallet {
            source,
            wallet: connection_id,
        },
    )))
}
