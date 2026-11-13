#![doc = r" The Bitcoin network and wallet alias an eligible owned connection contributes to a combined scope."]

use crate::ProjectionError;
use clams_storage_sqlite::api::ConnectionKind;

#[doc = r" Returns the configured network and a revision-bound alias for an eligible"]
#[doc = r" owned Bitcoin wallet, even when that wallet has no captured history."]
pub(in crate::projection) fn eligible_wallet_scope(
    descriptor: &crate::connections::ConnectionDescriptor,
) -> Result<Option<(String, clams_bitcoin::archive::ArchiveSourceWallet)>, ProjectionError> {
    let Some(configuration) = descriptor.configuration.as_ref() else {
        return Ok(None);
    };
    configuration
        .configuration
        .validate_for_kind(descriptor.connection.kind)
        .map_err(ProjectionError::SourceStorage)?;
    let Some(settings) = configuration.configuration.settings.as_ref() else {
        return Ok(None);
    };
    let network = match (descriptor.connection.kind, settings) {
        (
            ConnectionKind::Descriptor,
            clams_storage_sqlite::api::catalogue::ConnectionSettings::BitcoinDescriptor(settings),
        ) => Some(settings.network),
        (
            ConnectionKind::XPub,
            clams_storage_sqlite::api::catalogue::ConnectionSettings::BitcoinXpub(settings),
        ) => Some(settings.network),
        (
            ConnectionKind::Address,
            clams_storage_sqlite::api::catalogue::ConnectionSettings::BitcoinAddress(settings),
        ) => Some(settings.network),
        (
            ConnectionKind::CoreLn,
            clams_storage_sqlite::api::catalogue::ConnectionSettings::CoreLn(settings),
        ) if settings.sync_profile
            == clams_storage_sqlite::api::catalogue::CoreLnSyncProfile::NativeHistory =>
        {
            Some(settings.network)
        }
        (
            ConnectionKind::Lnd,
            clams_storage_sqlite::api::catalogue::ConnectionSettings::Lnd(settings),
        ) if settings.profile.includes_native() => Some(settings.network),
        _ => None,
    };
    let Some(network) = network else {
        return Ok(None);
    };
    let connection_id = descriptor.connection.id;
    let source = format!(
        "clams:eligible-bitcoin-wallet:v1:{connection_id}:{}",
        configuration.revision.0
    );
    Ok(Some((
        network.to_string(),
        clams_bitcoin::archive::ArchiveSourceWallet {
            source,
            wallet: connection_id,
        },
    )))
}
