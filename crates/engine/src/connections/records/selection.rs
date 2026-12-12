#![doc = "Selects the existing archive reader for one connection and requested record collection."]

use super::ConnectionRecordKind;
use crate::{EngineRead, connections::ConnectionDescriptor};
use clams_storage_sqlite::{
    LndRecordKind,
    api::{ConnectionKind, ConnectionState, StorageError, catalogue::ConnectionSettings},
};

pub(super) enum Reader {
    Lightning(LndRecordKind),
    Bitcoin(bitcoin::Network),
    Liquid,
    Nwc,
    Phoenixd,
    LndOutputs,
}

impl Reader {
    pub(super) fn select(
        read: &EngineRead<'_>,
        descriptor: &ConnectionDescriptor,
        kind: ConnectionRecordKind,
    ) -> Result<Self, StorageError> {
        if descriptor.connection.state != ConnectionState::Active {
            return Err(StorageError::InvalidInput(
                "record browsing requires an active connection".into(),
            ));
        }
        let family = descriptor.connection.kind;
        match (family, kind) {
            (
                ConnectionKind::CoreLn
                | ConnectionKind::Lnd
                | ConnectionKind::Address
                | ConnectionKind::XPub
                | ConnectionKind::Descriptor,
                ConnectionRecordKind::Transactions,
            ) => Ok(Self::Bitcoin(bitcoin_network(read, descriptor)?)),
            (ConnectionKind::CoreLn | ConnectionKind::Lnd, kind) => lightning(family, kind),
            (ConnectionKind::Nwc, ConnectionRecordKind::Transactions) => Ok(Self::Nwc),
            (ConnectionKind::Phoenixd, ConnectionRecordKind::Payments) => Ok(Self::Phoenixd),
            (ConnectionKind::LiquidDescriptor, ConnectionRecordKind::Transactions) => {
                let Some(ConnectionSettings::LiquidDescriptor(_)) = settings(descriptor) else {
                    return Err(unconfigured());
                };
                Ok(Self::Liquid)
            }
            _ => Err(unsupported(family, kind)),
        }
    }
}

fn lightning(family: ConnectionKind, kind: ConnectionRecordKind) -> Result<Reader, StorageError> {
    let native = match kind {
        ConnectionRecordKind::Invoices => LndRecordKind::Invoices,
        ConnectionRecordKind::Payments => LndRecordKind::Payments,
        ConnectionRecordKind::Forwards => LndRecordKind::Forwards,
        ConnectionRecordKind::Channels => LndRecordKind::AllChannels,
        ConnectionRecordKind::WalletOutputs if family == ConnectionKind::Lnd => {
            return Ok(Reader::LndOutputs);
        }
        ConnectionRecordKind::WalletOutputs => LndRecordKind::WalletOutputs,
        ConnectionRecordKind::Transactions => return Err(unsupported(family, kind)),
    };
    Ok(Reader::Lightning(native))
}

fn bitcoin_network(
    read: &EngineRead<'_>,
    descriptor: &ConnectionDescriptor,
) -> Result<bitcoin::Network, StorageError> {
    match settings(descriptor) {
        Some(ConnectionSettings::CoreLn(settings)) => Ok(settings.network),
        Some(ConnectionSettings::Lnd(settings)) => Ok(settings.network),
        Some(ConnectionSettings::BitcoinAddress(settings)) => Ok(settings.network),
        Some(ConnectionSettings::BitcoinXpub(settings)) => Ok(settings.network),
        Some(ConnectionSettings::BitcoinDescriptor(settings)) => Ok(settings.network),
        None => read
            .stored_bitcoin_network(descriptor.connection.id)?
            .ok_or_else(unconfigured),
        _ => Err(unconfigured()),
    }
}

fn settings(descriptor: &ConnectionDescriptor) -> Option<&ConnectionSettings> {
    descriptor
        .configuration
        .as_ref()?
        .configuration
        .settings
        .as_ref()
}

fn unconfigured() -> StorageError {
    StorageError::MissingDependency("connection network is not configured".into())
}

fn unsupported(family: ConnectionKind, kind: ConnectionRecordKind) -> StorageError {
    StorageError::InvalidInput(format!(
        "{} records are not retained for {} connections",
        kind.as_str(),
        family.as_str()
    ))
}
