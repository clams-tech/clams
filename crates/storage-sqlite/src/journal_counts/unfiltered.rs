#![doc = r" Journal counts for queries without filters."]

use crate::api::StorageError;
use crate::api::journal::{
    JournalConnectionCount, JournalConnectionKindCount, JournalCountSummary, JournalKindCount,
    JournalReadLimits,
};

use super::{GroupedCounts, decode_count};
use crate::SqliteReadView;
use crate::codec::{decode_connection, map_sql_error};

pub(super) fn unfiltered_counts(
    view: &SqliteReadView,
    limits: JournalReadLimits,
) -> Result<JournalCountSummary, StorageError> {
    let total = view
        .connection
        .query_row("SELECT COUNT(*) FROM journals", [], |row| row.get(0))
        .map_err(|error| map_sql_error("counting all journals", error))
        .and_then(decode_count)?;
    let mut groups = GroupedCounts::new(limits);
    kind_counts(view, &mut groups)?;
    connection_counts(view, &mut groups)?;
    Ok(groups.into_summary(total))
}

fn kind_counts(view: &SqliteReadView, groups: &mut GroupedCounts) -> Result<(), StorageError> {
    let mut statement = view
        .connection
        .prepare("SELECT kind,COUNT(*) FROM journals GROUP BY kind ORDER BY kind")
        .map_err(|error| map_sql_error("preparing unfiltered journal kind counts", error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| map_sql_error("querying unfiltered journal kind counts", error))?;
    for row in rows {
        let (kind, count) =
            row.map_err(|error| map_sql_error("reading unfiltered journal kind count", error))?;
        groups.charge()?;
        groups.by_kind.push(JournalKindCount {
            kind,
            count: decode_count(count)?,
        });
    }
    Ok(())
}

#[doc = r" Counts each connection's journals by kind and in total from one query. Each connection's"]
#[doc = r" journals are found through its instruments' postings index, and a journal has one kind, so a"]
#[doc = r" connection's total is the sum of its kind counts."]
fn connection_counts(
    view: &SqliteReadView,
    groups: &mut GroupedCounts,
) -> Result<(), StorageError> {
    let mut statement = view
        .connection
        .prepare(
            "SELECT c.id,j.kind,COUNT(*) \
             FROM (SELECT DISTINCT connection_id AS id FROM instruments) c \
             CROSS JOIN journals j \
             WHERE j.journal_key IN (SELECT p.journal_key FROM postings p \
                   WHERE p.instrument_key IN \
                   (SELECT instrument_key FROM instruments WHERE connection_id=c.id)) \
             GROUP BY c.id,j.kind ORDER BY c.id,j.kind",
        )
        .map_err(|error| map_sql_error("preparing unfiltered connection-kind counts", error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|error| map_sql_error("querying unfiltered connection-kind counts", error))?;
    let mut kinds = Vec::new();
    let mut totals: Vec<JournalConnectionCount> = Vec::new();
    for row in rows {
        let (encoded, kind, count) =
            row.map_err(|error| map_sql_error("reading unfiltered connection-kind count", error))?;
        let connection_id = decode_connection(&encoded)?;
        let count = decode_count(count)?;
        match totals.last_mut() {
            Some(total) if total.connection_id == connection_id => {
                total.count = total.count.checked_add(count).ok_or_else(|| {
                    StorageError::Corruption("journal connection count overflows".to_owned())
                })?;
            }
            _ => totals.push(JournalConnectionCount {
                connection_id,
                count,
            }),
        }
        kinds.push(JournalConnectionKindCount {
            connection_id,
            kind,
            count,
        });
    }
    for total in totals {
        groups.charge()?;
        groups.by_connection.push(total);
    }
    for kind in kinds {
        groups.charge()?;
        groups.by_connection_kind.push(kind);
    }
    Ok(())
}
