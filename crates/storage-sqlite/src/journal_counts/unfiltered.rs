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
    connection_kind_counts(view, &mut groups)?;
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

fn connection_counts(
    view: &SqliteReadView,
    groups: &mut GroupedCounts,
) -> Result<(), StorageError> {
    let mut statement = view
        .connection
        .prepare(
            "SELECT connection_id,COUNT(*) \
             FROM (SELECT DISTINCT connection_id,journal_key FROM postings) \
             GROUP BY connection_id ORDER BY connection_id",
        )
        .map_err(|error| map_sql_error("preparing unfiltered journal connection counts", error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| map_sql_error("querying unfiltered journal connection counts", error))?;
    for row in rows {
        let (encoded, count) = row
            .map_err(|error| map_sql_error("reading unfiltered journal connection count", error))?;
        groups.charge()?;
        groups.by_connection.push(JournalConnectionCount {
            connection_id: decode_connection(&encoded)?,
            count: decode_count(count)?,
        });
    }
    Ok(())
}

fn connection_kind_counts(
    view: &SqliteReadView,
    groups: &mut GroupedCounts,
) -> Result<(), StorageError> {
    let mut statement = view
        .connection
        .prepare(
            "SELECT h.connection_id,j.kind,COUNT(*) \
             FROM (SELECT DISTINCT connection_id,journal_key FROM postings) h \
             JOIN journals j ON j.journal_key=h.journal_key \
             GROUP BY h.connection_id,j.kind ORDER BY h.connection_id,j.kind",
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
    for row in rows {
        let (encoded, kind, count) =
            row.map_err(|error| map_sql_error("reading unfiltered connection-kind count", error))?;
        groups.charge()?;
        groups.by_connection_kind.push(JournalConnectionKindCount {
            connection_id: decode_connection(&encoded)?,
            kind,
            count: decode_count(count)?,
        });
    }
    Ok(())
}
