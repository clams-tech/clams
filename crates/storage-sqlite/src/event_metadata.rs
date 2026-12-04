#![doc = r" Journal metadata records: replacement and batched hydration."]

use std::collections::BTreeMap;

use crate::api::event_metadata::{
    CustodialFeePayer, EventAccountAdjustment, EventBtcFiatOverride, EventCustody, EventMetadata,
    EventTaxTreatment,
};
use crate::api::{PageLimit, StorageError};
use clams_ledger::Revision;
use clams_ledger::{Decimal, JournalId, LineId};
use clams_source::EventId;
use rusqlite::{Connection, Transaction, params, params_from_iter, types::Value};

use crate::codec::{
    account_blob, decode_account, decode_i128, decode_timestamp, i128_blob, map_sql_error,
};

struct EncodedTreatment<'record> {
    kind: Option<&'static str>,
    basis_mantissa: Option<[u8; 16]>,
    basis_precision: Option<i64>,
    pair: Option<&'record str>,
    acquired_seconds: Option<i64>,
    acquired_nanos: Option<i64>,
    loss_mantissa: Option<[u8; 16]>,
    loss_precision: Option<i64>,
}

fn encode_treatment(treatment: Option<&EventTaxTreatment>) -> EncodedTreatment<'_> {
    match treatment {
        None => EncodedTreatment {
            kind: None,
            basis_mantissa: None,
            basis_precision: None,
            pair: None,
            acquired_seconds: None,
            acquired_nanos: None,
            loss_mantissa: None,
            loss_precision: None,
        },
        Some(EventTaxTreatment::NonRealization) => EncodedTreatment {
            kind: Some("non_realization"),
            basis_mantissa: None,
            basis_precision: None,
            pair: None,
            acquired_seconds: None,
            acquired_nanos: None,
            loss_mantissa: None,
            loss_precision: None,
        },
        Some(EventTaxTreatment::WriteOff) => EncodedTreatment {
            kind: Some("write_off"),
            basis_mantissa: None,
            basis_precision: None,
            pair: None,
            acquired_seconds: None,
            acquired_nanos: None,
            loss_mantissa: None,
            loss_precision: None,
        },
        Some(EventTaxTreatment::CarryoverBasis {
            basis,
            pair,
            acquired_at,
            loss_basis,
        }) => EncodedTreatment {
            kind: Some("carryover_basis"),
            basis_mantissa: Some(i128_blob(basis.mantissa())),
            basis_precision: Some(i64::from(basis.scale())),
            pair: Some(pair.as_str()),
            acquired_seconds: Some(acquired_at.timestamp()),
            acquired_nanos: Some(i64::from(acquired_at.timestamp_subsec_nanos())),
            loss_mantissa: loss_basis.map(|value| i128_blob(value.mantissa())),
            loss_precision: loss_basis.map(|value| i64::from(value.scale())),
        },
    }
}

pub(crate) fn replace(
    transaction: &Transaction<'_>,
    record: &EventMetadata,
) -> Result<(), StorageError> {
    record.validate()?;
    if !record.carries_user_decisions() {
        transaction
            .execute(
                "DELETE FROM event_metadata WHERE event_id = ?1",
                params![record.event_id.as_str()],
            )
            .map_err(|error| map_sql_error("removing empty event metadata", error))?;
        return Ok(());
    }
    let (rate, precision, pair) = match &record.btc_fiat_override {
        Some(value) => (
            Some(i128_blob(value.rate.mantissa())),
            Some(i64::from(value.rate.scale())),
            Some(value.pair.as_str()),
        ),
        None => (None, None, None),
    };
    let treatment = encode_treatment(record.tax_treatment.as_ref());
    let (custody_asset, custody_liability, custody_fee_payer) = match &record.custody {
        Some(custody) => (
            Some(account_blob(custody.asset_account)),
            Some(account_blob(custody.liability_account)),
            Some(custody.fee_payer.as_str()),
        ),
        None => (None, None, None),
    };
    transaction
        .execute(
            "INSERT INTO event_metadata(event_id, revision, note, note_search, excluded, rate_mantissa, rate_precision, rate_pair, tax_treatment, carryover_basis_mantissa, carryover_basis_precision, carryover_pair, carryover_acquired_seconds, carryover_acquired_nanos, carryover_loss_basis_mantissa, carryover_loss_basis_precision, custody_asset_account, custody_liability_account, custody_fee_payer) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19) ON CONFLICT(event_id) DO UPDATE SET revision = excluded.revision, note = excluded.note, note_search = excluded.note_search, excluded = excluded.excluded, rate_mantissa = excluded.rate_mantissa, rate_precision = excluded.rate_precision, rate_pair = excluded.rate_pair, tax_treatment = excluded.tax_treatment, carryover_basis_mantissa = excluded.carryover_basis_mantissa, carryover_basis_precision = excluded.carryover_basis_precision, carryover_pair = excluded.carryover_pair, carryover_acquired_seconds = excluded.carryover_acquired_seconds, carryover_acquired_nanos = excluded.carryover_acquired_nanos, carryover_loss_basis_mantissa = excluded.carryover_loss_basis_mantissa, carryover_loss_basis_precision = excluded.carryover_loss_basis_precision, custody_asset_account = excluded.custody_asset_account, custody_liability_account = excluded.custody_liability_account, custody_fee_payer = excluded.custody_fee_payer",
            params![
                record.event_id.as_str(),
                record.revision.0,
                record.note,
                record.note.as_ref().map(|note| crate::api::event_metadata::normalize_event_note_search(note)),
                i64::from(record.excluded),
                rate,
                precision,
                pair,
                treatment.kind,
                treatment.basis_mantissa,
                treatment.basis_precision,
                treatment.pair,
                treatment.acquired_seconds,
                treatment.acquired_nanos,
                treatment.loss_mantissa,
                treatment.loss_precision,
                custody_asset,
                custody_liability,
                custody_fee_payer,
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
    if !has_any_metadata(connection)? {
        return Ok(vec![None; ids.len()]);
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

fn has_any_metadata(connection: &Connection) -> Result<bool, StorageError> {
    let mut statement = connection
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM event_metadata)")
        .map_err(|error| map_sql_error("probing event metadata presence", error))?;
    statement
        .query_row([], |row| row.get::<_, bool>(0))
        .map_err(|error| map_sql_error("probing event metadata presence", error))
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
        .prepare_cached(&sql)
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
        .prepare_cached(&sql)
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
                changed_at: decode_timestamp(seconds, nanos, "journal account adjustment")?,
            });
    }
    Ok(())
}

#[doc = "SQL predicate selecting `event_metadata` rows `m` that carry at least one user decision."]
pub(crate) const NON_EMPTY_METADATA_SQL: &str = "(m.note IS NOT NULL OR m.excluded = 1 OR m.rate_pair IS NOT NULL OR m.tax_treatment IS NOT NULL OR m.custody_asset_account IS NOT NULL OR EXISTS(SELECT 1 FROM event_metadata_tags t WHERE t.event_id = m.event_id) OR EXISTS(SELECT 1 FROM journal_account_adjustments a WHERE a.event_id = m.event_id))";

#[doc = "Deletes `event_metadata` rows that no longer carry any user metadata."]
pub(crate) fn delete_empty_rows(transaction: &Transaction<'_>) -> Result<(), StorageError> {
    transaction
        .execute(
            &format!("DELETE FROM event_metadata WHERE event_id IN (SELECT m.event_id FROM event_metadata m WHERE NOT {NON_EMPTY_METADATA_SQL})"),
            [],
        )
        .map_err(|error| map_sql_error("deleting empty event metadata rows", error))?;
    Ok(())
}

mod headers;
use headers::read_headers;

mod orphans;
pub use orphans::EventMetadataScan;
pub(crate) use orphans::RETAINED_EVENT_SQL;
