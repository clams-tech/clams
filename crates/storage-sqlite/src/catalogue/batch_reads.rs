#![doc = r" Batched catalogue reads by requested identity."]

use super::{
    Connection, ConnectionConfigurationRecord, ConnectionId, PageLimit, StorageError, Value,
    connection_blob, decode, map_sql_error, params_from_iter, rows::RecordTable, validate_batch,
    validate_configuration_for_connection,
};

#[doc = "Builds the `(ordinal, id)` VALUES list and its bound parameters for a catalogue batch."]
fn requested_rows(
    count: usize,
    ids: impl Iterator<Item = Value>,
) -> Result<(String, Vec<Value>), StorageError> {
    let mut requested = String::new();
    let mut values = Vec::with_capacity(count.saturating_mul(2));
    for (ordinal, id) in ids.enumerate() {
        if ordinal != 0 {
            requested.push(',');
        }
        requested.push_str("(?, ?)");
        values.push(Value::Integer(i64::try_from(ordinal).map_err(
            StorageError::invalid_because("catalogue batch ordinal exceeds SQLite range"),
        )?));
        values.push(id);
    }
    Ok((requested, values))
}

fn decode_batch_configuration(
    bytes: Option<&[u8]>,
    kind: Option<String>,
    ids: &[ConnectionId],
    ordinal: usize,
) -> Result<Option<ConnectionConfigurationRecord>, StorageError> {
    let record: Option<ConnectionConfigurationRecord> = bytes.map(decode).transpose()?;
    if let Some(record) = &record {
        record.validate()?;
        let kind = kind
            .ok_or_else(|| StorageError::Corruption("configuration connection missing".into()))?
            .parse()?;
        validate_configuration_for_connection(
            record,
            kind,
            ids.get(ordinal).copied().ok_or_else(|| {
                StorageError::Corruption(
                    "connection configuration batch returned an invalid ordinal".into(),
                )
            }),
        )?;
    }
    Ok(record)
}

pub(super) fn batch_records<T>(
    db: &Connection,
    table: &RecordTable<T>,
    ids: &[[u8; 16]],
    limit: PageLimit,
) -> Result<Vec<Option<T>>, StorageError> {
    validate_batch(ids.len(), limit)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (requested, values) =
        requested_rows(ids.len(), ids.iter().map(|id| Value::Blob(id.to_vec())))?;
    let sql = format!(
        "WITH requested(request_ordinal,request_id) AS (VALUES {requested}) SELECT requested.request_ordinal, records.* FROM requested LEFT JOIN ({}) records ON records.id=requested.request_id",
        table.select("deleted_revision IS NULL")
    );
    let mut statement = db
        .prepare(&sql)
        .map_err(|e| map_sql_error("preparing catalogue batch", e))?;
    let mut rows = statement
        .query(params_from_iter(values))
        .map_err(|e| map_sql_error("querying catalogue batch", e))?;
    let mut output = std::iter::repeat_with(|| None)
        .take(ids.len())
        .collect::<Vec<Option<Option<T>>>>();
    while let Some(row) = rows
        .next()
        .map_err(|e| map_sql_error("reading catalogue batch", e))?
    {
        let ordinal: usize = row
            .get("request_ordinal")
            .map_err(|e| map_sql_error("reading catalogue batch ordinal", e))?;
        let present = row
            .get::<_, Option<Vec<u8>>>("id")
            .map_err(|e| map_sql_error("reading catalogue batch identity", e))?
            .is_some();
        let record = if present {
            Some((table.decode)(row)?)
        } else {
            None
        };
        let slot = output.get_mut(ordinal).ok_or_else(|| {
            StorageError::Corruption("catalogue batch returned an invalid ordinal".to_owned())
        })?;
        if slot.replace(record).is_some() {
            return Err(StorageError::Corruption(
                "catalogue batch returned a duplicate ordinal".to_owned(),
            ));
        }
    }
    let mut output = output
        .into_iter()
        .map(|slot| {
            slot.ok_or_else(|| {
                StorageError::Corruption("catalogue batch omitted an ordinal".to_owned())
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    table.attach_children(db, &mut output.iter_mut().flatten().collect::<Vec<_>>())?;
    Ok(output)
}

pub(super) fn batch_json_connections(
    db: &Connection,
    ids: &[ConnectionId],
    limit: PageLimit,
) -> Result<Vec<Option<ConnectionConfigurationRecord>>, StorageError> {
    validate_batch(ids.len(), limit)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (requested, values) = requested_rows(
        ids.len(),
        ids.iter()
            .map(|id| Value::Blob(connection_blob(*id).to_vec())),
    )?;
    let sql = format!(
        "WITH requested(ordinal,id) AS (VALUES {requested}) SELECT requested.ordinal, records.record_json, connections.kind FROM requested LEFT JOIN catalogue_connection_configurations records ON records.id=requested.id AND records.deleted_revision IS NULL LEFT JOIN connections ON connections.id=requested.id"
    );
    let mut statement = db
        .prepare(&sql)
        .map_err(|e| map_sql_error("preparing connection configuration batch", e))?;
    let rows = statement
        .query_map(params_from_iter(values), |row| {
            Ok((
                row.get::<_, usize>(0)?,
                row.get::<_, Option<Vec<u8>>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|e| map_sql_error("querying connection configuration batch", e))?;
    let mut output = std::iter::repeat_with(|| None)
        .take(ids.len())
        .collect::<Vec<Option<Option<ConnectionConfigurationRecord>>>>();
    for row in rows {
        let (ordinal, raw, kind) =
            row.map_err(|e| map_sql_error("reading connection configuration batch", e))?;
        let record = decode_batch_configuration(raw.as_deref(), kind, ids, ordinal)?;
        let slot = output.get_mut(ordinal).ok_or_else(|| {
            StorageError::Corruption(
                "connection configuration batch returned an invalid ordinal".to_owned(),
            )
        })?;
        if slot.replace(record).is_some() {
            return Err(StorageError::Corruption(
                "connection configuration batch returned a duplicate ordinal".to_owned(),
            ));
        }
    }
    output
        .into_iter()
        .map(|slot| {
            slot.ok_or_else(|| {
                StorageError::Corruption(
                    "connection configuration batch omitted an ordinal".to_owned(),
                )
            })
        })
        .collect()
}
