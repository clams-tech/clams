#![doc = "Reads remembered material only for a live matching connection configuration."]

use clams_ledger::{ConnectionId, Generation, Revision};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{
    ConnectionMaterial, ConnectionMaterialBinding, SqliteReadView, SqliteStorage,
    api::StorageError,
    codec::{connection_blob, decode_onchain_source, map_sql_error},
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
    let conn_blob = connection_blob(connection_id);
    let header = database
        .query_row(
            "SELECT m.generation,m.configuration_revision,m.source_id,m.source_revision \
             FROM connection_material m \
             JOIN connections c ON c.id=m.connection_id AND c.generation=m.generation AND c.state=1 \
             JOIN catalogue_connection_configurations f ON f.id=m.connection_id \
             AND f.revision=m.configuration_revision AND f.deleted_revision IS NULL \
             WHERE m.connection_id=?1",
            params![conn_blob],
            decode_header,
        )
        .optional()
        .map_err(|error| map_sql_error("reading application connection material", error))?;
    let Some((generation, configuration_revision, source_id, source_revision)) = header else {
        return Ok(None);
    };
    let source = match (source_id, source_revision) {
        (None, None) => None,
        (Some(bytes), Some(revision)) => Some((decode_onchain_source(&bytes)?, Revision(revision))),
        _ => {
            return Err(StorageError::Corruption(
                "application material RPC source binding is incomplete".to_owned(),
            ));
        }
    };
    let mut material = ConnectionMaterial {
        binding: ConnectionMaterialBinding {
            connection_id,
            generation,
            configuration_revision,
            source,
        },
        rune: None,
        macaroon: None,
        lnc_pairing: None,
        client_secret: None,
        password: None,
        ca: None,
        rpc_cookie: None,
        liquid_viewing: None,
        plugin_secret: None,
    };
    let mut statement = database
        .prepare_cached(
            "SELECT kind, value FROM connection_material_secrets WHERE connection_id=?1",
        )
        .map_err(|error| map_sql_error("reading application connection secrets", error))?;
    let mut rows = statement
        .query(params![conn_blob])
        .map_err(|error| map_sql_error("querying application connection secrets", error))?;
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("scanning application connection secrets", error))?
    {
        let kind: i64 = row
            .get(0)
            .map_err(|error| map_sql_error("reading application secret kind", error))?;
        let value: Vec<u8> = row
            .get(1)
            .map_err(|error| map_sql_error("reading application secret bytes", error))?;
        assign_secret(&mut material, kind, value)?;
    }
    Ok(Some(material))
}

type HeaderRow = (Generation, Revision, Option<Vec<u8>>, Option<u64>);

fn decode_header(row: &Row<'_>) -> rusqlite::Result<HeaderRow> {
    Ok((
        Generation(row.get(0)?),
        Revision(row.get(1)?),
        row.get(2)?,
        row.get(3)?,
    ))
}

fn assign_secret(
    material: &mut ConnectionMaterial,
    kind: i64,
    value: Vec<u8>,
) -> Result<(), StorageError> {
    let slot = match kind {
        1 => &mut material.rune,
        2 => &mut material.macaroon,
        3 => &mut material.lnc_pairing,
        4 => &mut material.client_secret,
        5 => &mut material.password,
        6 => &mut material.ca,
        7 => &mut material.rpc_cookie,
        8 => &mut material.liquid_viewing,
        9 => &mut material.plugin_secret,
        _ => {
            return Err(StorageError::Corruption(format!(
                "unknown connection_material_secrets kind {kind}"
            )));
        }
    };
    *slot = Some(value);
    Ok(())
}
