#![doc = r" Journal metadata records: replacement and batched hydration."]

use std::collections::BTreeMap;

use crate::api::event_metadata::{EventAccountAdjustment, EventBtcFiatOverride, EventMetadata};
use crate::api::{PageLimit, StorageError};
use clams_ledger::Revision;
use clams_ledger::{Decimal, JournalId, LineId};
use clams_source::EventId;
use rusqlite::{Connection, Transaction, params, params_from_iter, types::Value};

use crate::codec::{
    account_blob, decode_account, decode_datetime, decode_i128, i128_blob, map_sql_error,
};

pub(crate) fn replace(
    transaction: &Transaction<'_>,
    record: &EventMetadata,
) -> Result<(), StorageError> {
    record.validate()?;
    let (rate, precision, pair) = match &record.btc_fiat_override {
        Some(value) => (
            Some(i128_blob(value.rate.mantissa())),
            Some(i64::from(value.rate.scale())),
            Some(value.pair.as_str()),
        ),
        None => (None, None, None),
    };
    transaction
        .execute(
            "INSERT INTO event_metadata(event_id, revision, note, note_search, excluded, btc_fiat_rate_mantissa, btc_fiat_rate_precision, btc_fiat_pair) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(event_id) DO UPDATE SET revision = excluded.revision, note = excluded.note, note_search = excluded.note_search, excluded = excluded.excluded, btc_fiat_rate_mantissa = excluded.btc_fiat_rate_mantissa, btc_fiat_rate_precision = excluded.btc_fiat_rate_precision, btc_fiat_pair = excluded.btc_fiat_pair",
            params![
                record.event_id.as_str(),
                record.revision.0,
                record.note,
                record.note.as_ref().map(|note| crate::api::event_metadata::normalize_event_note_search(note)),
                i64::from(record.excluded),
                rate,
                precision,
                pair,
            ],
        )
        .map_err(|error| map_sql_error("writing event metadata", error))?;
    transaction
        .execute(
            "DELETE FROM event_metadata_tags WHERE event_id = ?1",
            params![record.event_id.as_str()],
        )
        .map_err(|error| map_sql_error("replacing event metadata tags", error))?;
    transaction
        .execute(
            "DELETE FROM journal_account_adjustments WHERE event_id = ?1",
            params![record.event_id.as_str()],
        )
        .map_err(|error| map_sql_error("replacing journal account adjustments", error))?;
    let mut insert_tag = transaction
        .prepare_cached("INSERT INTO event_metadata_tags(event_id, tag) VALUES(?1, ?2)")
        .map_err(|error| map_sql_error("preparing journal tag writes", error))?;
    for tag in &record.tags {
        insert_tag
            .execute(params![record.event_id.as_str(), tag])
            .map_err(|error| map_sql_error("writing event metadata tag", error))?;
    }
    let mut insert_adjustment = transaction
        .prepare_cached("INSERT INTO journal_account_adjustments(event_id, journal_id, line_id, account_id, effective_seconds, effective_nanos) VALUES(?1, ?2, ?3, ?4, ?5, ?6)")
        .map_err(|error| map_sql_error("preparing journal account adjustment writes", error))?;
    for adjustment in &record.account_adjustments {
        insert_adjustment
            .execute(params![
                record.event_id.as_str(),
                adjustment.journal_id.as_str(),
                adjustment.line_id.as_str(),
                account_blob(adjustment.account_id),
                adjustment.changed_at.timestamp(),
                i64::from(adjustment.changed_at.timestamp_subsec_nanos()),
            ])
            .map_err(|error| map_sql_error("writing journal account adjustment", error))?;
    }
    Ok(())
}

pub(crate) fn batch(
    connection: &Connection,
    ids: &[EventId],
    limit: PageLimit,
) -> Result<Vec<Option<EventMetadata>>, StorageError> {
    let max_rows = limit.rows();
    let key_count = u64::try_from(ids.len())
        .map_err(|error| StorageError::backend("counting event metadata batch keys", error))?;
    if key_count > u64::from(max_rows) {
        return Err(StorageError::LimitExceeded {
            resource: "event metadata batch keys",
            maximum: u64::from(max_rows),
            actual: key_count,
        });
    }
    batch_records(connection, ids)
}

#[doc = "Loads the requested local metadata records in request order without a work or byte budget."]
pub(crate) fn batch_records(
    connection: &Connection,
    ids: &[EventId],
) -> Result<Vec<Option<EventMetadata>>, StorageError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut unique = ids.iter().map(EventId::as_str).collect::<Vec<_>>();
    unique.sort_unstable();
    unique.dedup();
    let mut records = BTreeMap::new();
    for chunk in unique.chunks(crate::codec::SQLITE_VARIABLE_CHUNK) {
        let placeholders = numbered_placeholders(chunk.len());
        let values = chunk
            .iter()
            .map(|value| Value::Text((*value).to_owned()))
            .collect::<Vec<_>>();
        records.extend(read_headers(connection, &placeholders, &values)?);
    }
    if records.is_empty() {
        return Ok(vec![None; ids.len()]);
    }
    let found: Vec<String> = records.keys().cloned().collect();
    for chunk in found.chunks(crate::codec::SQLITE_VARIABLE_CHUNK) {
        let placeholders = numbered_placeholders(chunk.len());
        let values = chunk
            .iter()
            .map(|value| Value::Text(value.clone()))
            .collect::<Vec<_>>();
        load_tags(connection, &placeholders, &values, &mut records)?;
        load_adjustments(connection, &placeholders, &values, &mut records)?;
    }
    for record in records.values() {
        record.validate()?;
    }
    Ok(ids
        .iter()
        .map(|id| records.get(id.as_str()).cloned())
        .collect())
}

fn numbered_placeholders(count: usize) -> String {
    (1..=count)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn load_tags(
    connection: &Connection,
    placeholders: &str,
    values: &[Value],
    records: &mut BTreeMap<String, EventMetadata>,
) -> Result<(), StorageError> {
    let sql = format!(
        "SELECT event_id, tag FROM event_metadata_tags WHERE event_id IN ({placeholders}) ORDER BY event_id, tag"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| map_sql_error("preparing event metadata tags", error))?;
    let rows = statement
        .query_map(params_from_iter(values.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| map_sql_error("querying event metadata tags", error))?;
    for row in rows {
        let (event_id, tag) =
            row.map_err(|error| map_sql_error("reading event metadata tag", error))?;
        records
            .get_mut(&event_id)
            .ok_or_else(|| {
                StorageError::Corruption(
                    "journal tag references missing metadata header".to_owned(),
                )
            })?
            .tags
            .push(tag);
    }
    Ok(())
}

fn load_adjustments(
    connection: &Connection,
    placeholders: &str,
    values: &[Value],
    records: &mut BTreeMap<String, EventMetadata>,
) -> Result<(), StorageError> {
    let sql = ::std::format!(
        "SELECT event_id, journal_id, line_id, account_id, effective_seconds, effective_nanos FROM journal_account_adjustments WHERE event_id IN ({placeholders}) ORDER BY event_id, journal_id, line_id"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| map_sql_error("preparing journal account adjustments", error))?;
    let rows = statement
        .query_map(params_from_iter(values.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Vec<u8>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, u32>(5)?,
            ))
        })
        .map_err(|error| map_sql_error("querying journal account adjustments", error))?;
    for row in rows {
        let (event_id, journal_id, line_id, account, seconds, nanos) =
            row.map_err(|error| map_sql_error("reading journal account adjustment", error))?;
        records
            .get_mut(&event_id)
            .ok_or_else(|| {
                StorageError::Corruption(
                    "journal account adjustment references missing metadata header".to_owned(),
                )
            })?
            .account_adjustments
            .push(EventAccountAdjustment {
                journal_id: JournalId::new(&journal_id)
                    .map_err(StorageError::corrupt_because("invalid adjusted journal ID"))?,
                line_id: LineId::new(&line_id).map_err(|error| {
                    StorageError::Corruption(::std::format!("invalid adjusted line ID: {error}"))
                })?,
                account_id: decode_account(&account)?,
                changed_at: decode_datetime(seconds, nanos, "journal account adjustment")?,
            });
    }
    Ok(())
}

mod headers;
use headers::read_headers;

mod orphans;
pub use orphans::EventMetadataScan;
pub(crate) use orphans::RETAINED_EVENT_SQL;
