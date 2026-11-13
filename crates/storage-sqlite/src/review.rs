#![doc = r" Direct typed review reads."]

use crate::api::review::ReviewCursor;
use crate::api::{
    JournalIssue, JournalIssueFilter, JournalIssueKind, Page, PageLimit, StorageError,
};
use rusqlite::{Connection, Row, params};

use crate::SqliteReadView;
use crate::codec::map_sql_error;

fn sql(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading review state", error)
}
fn check_cursor<K>(
    view: &SqliteReadView,
    cursor: Option<&ReviewCursor<K>>,
    collection: &str,
) -> Result<(), StorageError> {
    if cursor.is_some_and(|cursor| {
        cursor.root_id != view.root.root_id
            || cursor.revision != view.root.data_revision
            || cursor.collection != collection
    }) {
        return Err(StorageError::stale_cursor("review"));
    }
    Ok(())
}
fn page<T, K: Clone>(
    view: &SqliteReadView,
    collection: &str,
    limit: PageLimit,
    rows: &mut rusqlite::Rows<'_>,
    mut read: impl FnMut(&Row<'_>) -> Result<(T, K), StorageError>,
) -> Result<Page<T, ReviewCursor<K>>, StorageError> {
    let row_limit = usize::try_from(limit.rows()).map_err(StorageError::invalid_because(
        "review page row limit is not representable",
    ))?;
    let mut items = Vec::new();
    let mut last = None;
    while let Some(row) = rows.next().map_err(sql)? {
        if items.len() == row_limit {
            return Ok(Page { items, next: last });
        }
        let (item, key) = read(row)?;
        items.push(item);
        last = Some(ReviewCursor {
            root_id: view.root.root_id,
            revision: view.root.data_revision,
            collection: collection.into(),
            after: key,
        });
    }
    Ok(Page { items, next: None })
}

mod issues;

