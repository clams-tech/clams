#![doc = r" Catalogue integrity issues for connection bindings and configuration records."]

use super::{
    Connection, ConnectionConfigurationRecord, StorageError, all_accounts, connection_blob,
    connection_kind, decode, map_sql_error, validate_chart,
};

mod classification;

pub(super) use classification::classification_changed;

pub(crate) fn integrity_issues(db: &Connection) -> Result<Vec<String>, StorageError> {
    let mut issues = Vec::new();
    issues.extend(super::source_reservations::integrity_issues(db)?);
    if let Err(error) = validate_chart(&all_accounts(db)?) {
        issues.push(error.to_string());
    }
    let orphan:u64=db.query_row("SELECT count(*) FROM metadata_ownership h WHERE NOT EXISTS(SELECT 1 FROM metadata_owners o WHERE o.target_kind=h.target_kind AND o.target_id=h.target_id) OR (target_kind=1 AND NOT EXISTS(SELECT 1 FROM metadata m WHERE m.id=h.target_id)) OR (target_kind=2 AND NOT EXISTS(SELECT 1 FROM event_metadata j WHERE j.event_id=h.target_id))",[],|r|r.get(0)).map_err(|e|map_sql_error("checking owned metadata",e))?;
    if orphan != 0 {
        issues.push("metadata ownership has missing targets or owners".into());
    }
    let invalid_bindings = invalid_connection_bindings(db)?;
    if invalid_bindings != 0 {
        issues.push(format!(
            "catalogue connection configuration records: {invalid_bindings} mismatches"
        ));
    }
    Ok(issues)
}

fn invalid_connection_bindings(db: &Connection) -> Result<u64, StorageError> {
    let mut invalid = 0_u64;
    let mut statement = db
        .prepare(
            "SELECT id,record_json,deleted_at IS NOT NULL FROM catalogue_connection_configurations",
        )
        .map_err(|error| map_sql_error("checking connection configuration records", error))?;
    let mut rows = statement
        .query([])
        .map_err(|error| map_sql_error("querying connection configuration records", error))?;
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading connection configuration records", error))?
    {
        let id: Vec<u8> = row
            .get(0)
            .map_err(|error| map_sql_error("reading connection configuration identity", error))?;
        let record: ConnectionConfigurationRecord =
            decode(&row.get::<_, Vec<u8>>(1).map_err(|error| {
                map_sql_error("reading connection configuration bytes", error)
            })?)?;
        let deleted: bool = row
            .get(2)
            .map_err(|error| map_sql_error("reading connection configuration state", error))?;
        if invalid_connection_configuration_record(db, &id, &record, deleted)? {
            invalid = invalid.saturating_add(1);
        }
    }
    Ok(invalid)
}

fn invalid_connection_configuration_record(
    db: &Connection,
    id: &[u8],
    record: &ConnectionConfigurationRecord,
    deleted: bool,
) -> Result<bool, StorageError> {
    Ok(record.validate().is_err()
        || connection_blob(record.configuration.connection_id).as_slice() != id
        || record
            .configuration
            .validate_for_kind(connection_kind(db, record.configuration.connection_id)?)
            .is_err()
        || (!deleted
            && !super::source_reservations::configuration_matches(db, &record.configuration)?)
        || (!deleted && !super::source_reservations::watched_matches(db, &record.configuration)?))
}
