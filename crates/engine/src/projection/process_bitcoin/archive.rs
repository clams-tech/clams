#![doc = r" Reads native and script-backed Bitcoin archives into the combined index."]
use super::invalid;
use crate::{
    Engine, ProjectionError,
    connections::chain_archive::{ChainArchiveRecords, ChainArchiveScope},
};
use clams_bitcoin::archive::BitcoinArchiveRecord;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;

#[doc = r" Streams one retained source archive."]
pub(super) fn source_archive(
    engine: &Engine,
    connection_id: ConnectionId,
    kind: ConnectionKind,
) -> Result<
    Box<dyn Iterator<Item = Result<BitcoinArchiveRecord, ProjectionError>> + '_>,
    ProjectionError,
> {
    match kind {
        ConnectionKind::CoreLn => {
            let records =
                crate::connections::core_ln::archive::native_records(engine, connection_id)?;
            Ok(Box::new(records.into_iter().map(Ok)))
        }
        ConnectionKind::Descriptor | ConnectionKind::XPub | ConnectionKind::Address => {
            let scope = chain_scope(engine, connection_id, kind)?;
            let records = ChainArchiveRecords::open(&engine.store, scope).map_err(
                ProjectionError::invalid_because("compact chain archive is unavailable"),
            )?;
            Ok(Box::new(records.map(|item| {
                item.map_err(ProjectionError::invalid_because(
                    "compact chain archive record is invalid",
                ))
            })))
        }
        ConnectionKind::Lnd => Err(invalid(
            "LND native sources use retained observation archive",
        )),
        ConnectionKind::Nwc
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Phoenixd
        | ConnectionKind::Plugin
        | _ => Err(invalid("connection is not an ordinary Bitcoin source")),
    }
}

#[doc = r" The archive scope of a wallet or Address connection's chain archive."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails when `kind` has no chain archive, the connection was never synced, or its scope is unreadable."]
pub(super) fn chain_scope(
    engine: &Engine,
    connection_id: ConnectionId,
    kind: ConnectionKind,
) -> Result<ChainArchiveScope, ProjectionError> {
    match kind {
        ConnectionKind::Descriptor | ConnectionKind::XPub => engine
            .wallet_chain_scope(connection_id)
            .map_err(ProjectionError::invalid_because(
                "compact wallet archive is unavailable",
            ))?
            .ok_or(invalid(
                "the wallet has no chain archive; sync the connection before processing journals",
            )),
        ConnectionKind::Address => engine
            .address_chain_scope(connection_id)
            .map_err(ProjectionError::invalid_because(
                "compact Address archive is unavailable",
            ))?
            .ok_or(invalid(
                "the Address connection has no chain archive; sync the connection before processing journals",
            )),
        ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Phoenixd
        | ConnectionKind::Plugin
        | _ => Err(invalid("connection is not a chain-archive source")),
    }
}
