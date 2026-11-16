#![doc = "Reads remembered material only for a live matching connection configuration."]

use clams_ledger::{ConnectionId, Generation, OnchainSourceId, Revision};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{
    ConnectionMaterial, ConnectionMaterialBinding, SqliteReadView, SqliteStorage,
    api::StorageError,
    codec::{connection_blob, map_sql_error},
};

impl SqliteStorage {
    #[doc = "Reads private application material for the current active connection configuration."]
    #[doc = "# Errors"]
    #[doc = "Returns database or malformed-record errors without exposing credential inputs."]
    pub fn connection_material(
        &self,
        connection: ConnectionId,
    ) -> Result<Option<ConnectionMaterial>, StorageError> {
        read(&self.connection, connection)
    }
}

impl SqliteReadView {
    #[doc = "Reads private application material from this repeatable connection snapshot."]
    #[doc = "# Errors"]
    #[doc = "Returns database or malformed-record errors without exposing credential inputs."]
    pub fn connection_material(
        &self,
        connection: ConnectionId,
    ) -> Result<Option<ConnectionMaterial>, StorageError> {
        read(&self.connection, connection)
    }
}

pub(super) fn read(
    database: &Connection,
    connection_id: ConnectionId,
) -> Result<Option<ConnectionMaterial>, StorageError> {
    database
        .query_row(
            "SELECT m.generation,m.configuration_revision,m.source_id,m.source_revision,\
             m.rune,m.macaroon,m.lnc_pairing,m.client_secret,m.password,m.ca,m.rpc_cookie,\
             m.liquid_viewing,m.plugin_secret FROM connection_material m \
             JOIN connections c ON c.id=m.connection_id AND c.generation=m.generation AND c.state=1 \
             JOIN catalogue_connection_configurations f ON f.id=m.connection_id \
             AND f.revision=m.configuration_revision AND f.deleted_at IS NULL \
             WHERE m.connection_id=?1",
            params![connection_blob(connection_id)],
            |row| decode(row, connection_id),
        )
        .optional()
        .map_err(|error| map_sql_error("reading application connection material", error))
}

fn decode(row: &Row<'_>, connection_id: ConnectionId) -> rusqlite::Result<ConnectionMaterial> {
    let source = match (
        row.get::<_, Option<String>>(2)?,
        row.get::<_, Option<u64>>(3)?,
    ) {
        (None, None) => None,
        (Some(id), Some(revision)) => Some((
            id.parse::<OnchainSourceId>()
                .map_err(crate::codec::to_from_sql)?,
            Revision(revision),
        )),
        _ => {
            return Err(crate::codec::to_from_sql(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "application material RPC source binding is incomplete",
            )));
        }
    };
    Ok(ConnectionMaterial {
        binding: ConnectionMaterialBinding {
            connection_id,
            generation: Generation(row.get(0)?),
            configuration_revision: Revision(row.get(1)?),
            source,
        },
        rune: row.get(4)?,
        macaroon: row.get(5)?,
        lnc_pairing: row.get(6)?,
        client_secret: row.get(7)?,
        password: row.get(8)?,
        ca: row.get(9)?,
        rpc_cookie: row.get(10)?,
        liquid_viewing: row.get(11)?,
        plugin_secret: row.get(12)?,
    })
}
