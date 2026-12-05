#![doc = r" Set-based exact journal counts over the current journals."]

use crate::api::StorageError;
use crate::api::event_metadata::normalize_event_note_search;
use crate::api::journal::{
    JournalConnectionCount, JournalConnectionKindCount, JournalCountSummary, JournalKindCount,
    JournalPageQuery, JournalReadLimits,
};
use rusqlite::{params_from_iter, types::Value};

use crate::SqliteReadView;
use crate::codec::{account_blob, asset_blob, connection_blob, decode_connection, map_sql_error};

#[doc = r" Computes one exact count summary without reconstructing journal groups or postings."]
pub(crate) fn counts(
    view: &SqliteReadView,
    limits: JournalReadLimits,
    query: &JournalPageQuery,
) -> Result<JournalCountSummary, StorageError> {
    validate_count_query(limits, query)?;
    if is_unfiltered(query) {
        return unfiltered_counts(view, limits);
    }
    let (driver, predicate, parameters) = matched_query(&view.connection, query)?;
    let sql = grouped_counts_sql(
        &driver,
        &predicate,
        &crate::read::transfer_links::adjustments_cte(
            view.transfer_links()?,
            view.custody_overlays()?,
        ),
    );
    let mut statement = view
        .connection
        .prepare(&sql)
        .map_err(|error| map_sql_error("preparing exact journal counts", error))?;
    let mut rows = statement
        .query(params_from_iter(parameters.iter()))
        .map_err(|error| map_sql_error("querying exact journal counts", error))?;
    let mut total = None;
    let mut groups = GroupedCounts::new(limits);
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading exact journal counts", error))?
    {
        record_grouped_row(row, &mut total, &mut groups)?;
    }
    Ok(groups.into_summary(total.ok_or_else(|| {
        StorageError::Corruption("journal count query omitted its total".to_owned())
    })?))
}

#[doc = "Records one row of the grouped count query by its category column."]
fn record_grouped_row(
    row: &rusqlite::Row<'_>,
    total: &mut Option<u64>,
    groups: &mut GroupedCounts,
) -> Result<(), StorageError> {
    let category: i64 = row
        .get(0)
        .map_err(|error| map_sql_error("decoding journal count category", error))?;
    let count = decode_count(
        row.get(3)
            .map_err(|error| map_sql_error("decoding journal count", error))?,
    )?;
    match category {
        0 => {
            if total.replace(count).is_some() {
                return Err(StorageError::Corruption(
                    "journal count query returned duplicate totals".to_owned(),
                ));
            }
        }
        1 => {
            let kind: String = row
                .get(1)
                .map_err(|error| map_sql_error("decoding journal kind count", error))?;
            groups.charge()?;
            groups.by_kind.push(JournalKindCount { kind, count });
        }
        2 => {
            let encoded: Vec<u8> = row
                .get(2)
                .map_err(|error| map_sql_error("decoding journal connection count", error))?;
            let connection_id = decode_connection(&encoded)?;
            groups.charge()?;
            groups.by_connection.push(JournalConnectionCount {
                connection_id,
                count,
            });
        }
        3 => {
            let kind: String = row
                .get(1)
                .map_err(|error| map_sql_error("decoding connection-kind kind", error))?;
            let encoded: Vec<u8> = row
                .get(2)
                .map_err(|error| map_sql_error("decoding connection-kind identity", error))?;
            groups.charge()?;
            groups.by_connection_kind.push(JournalConnectionKindCount {
                connection_id: decode_connection(&encoded)?,
                kind,
                count,
            });
        }
        _ => {
            return Err(StorageError::Corruption(
                "journal count query returned an unknown category".to_owned(),
            ));
        }
    }
    Ok(())
}

fn decode_count(value: i64) -> Result<u64, StorageError> {
    u64::try_from(value).map_err(StorageError::corrupt_because("journal count was negative"))
}

fn grouped_counts_sql(driver: &str, predicate: &str, adjustments: &str) -> String {
    format!(
        "WITH RECURSIVE {adjustments}, matched(journal_key,kind) AS MATERIALIZED (
             SELECT j.journal_key,j.kind
             FROM {driver}
             WHERE {predicate}
         ),
         held(journal_key,kind,connection_id) AS MATERIALIZED (
             SELECT DISTINCT m.journal_key,m.kind,i.connection_id
             FROM matched m
             CROSS JOIN postings p ON p.journal_key=m.journal_key
             CROSS JOIN instruments i ON i.instrument_key=p.instrument_key
         )
         SELECT 0 AS category,NULL AS kind,NULL AS connection_id,COUNT(*) AS matched_count
         FROM matched
         UNION ALL
         SELECT 1,m.kind,NULL,COUNT(*)
         FROM matched m
         GROUP BY m.kind
         UNION ALL
         SELECT 2,NULL,h.connection_id,COUNT(*)
         FROM held h
         GROUP BY h.connection_id
         UNION ALL
         SELECT 3,h.kind,h.connection_id,COUNT(*)
         FROM held h
         GROUP BY h.connection_id,h.kind
         ORDER BY category,connection_id,kind"
    )
}

mod grouped;
mod query;
mod unfiltered;
use grouped::GroupedCounts;
use query::{is_unfiltered, matched_query};
use unfiltered::unfiltered_counts;

fn validate_count_query(
    limits: JournalReadLimits,
    query: &JournalPageQuery,
) -> Result<(), StorageError> {
    limits
        .validate()
        .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
    query
        .validate()
        .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
    if query.after.is_some() {
        return Err(StorageError::InvalidInput(
            "journal counts require a cursor-free query".to_owned(),
        ));
    }

    Ok(())
}
