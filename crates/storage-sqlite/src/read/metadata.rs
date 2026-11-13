#![doc = r" Batched and tag-paged reads of metadata records."]

use crate::api::{MetadataCursor, MetadataRecord, Page, PageLimit, StorageError};
use clams_ledger::Revision;
use rusqlite::{params, params_from_iter, types::Value};

use super::{
    SqliteReadView,
    batch_keys::{requested_text_values, validate_batch_keys},
};
use crate::codec::map_sql_error;

struct MetadataBatchRow {
    ordinal: usize,
    record: Option<MetadataRecord>,
    tag: Option<String>,
}

fn decode_metadata_batch_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MetadataBatchRow> {
    let ordinal: usize = row.get(0)?;
    let id: Option<String> = row.get(1)?;
    let record = id
        .map(|id| {
            Ok::<MetadataRecord, rusqlite::Error>(MetadataRecord {
                id,
                kind: row.get(2)?,
                version: row.get(3)?,
                value: row.get(4)?,
                tags: Vec::new(),
                revision: Revision(row.get(5)?),
            })
        })
        .transpose()?;
    let tag: Option<String> = row.get(6)?;
    Ok(MetadataBatchRow {
        ordinal,
        record,
        tag,
    })
}

#[doc = "Bounds the joined batch rows: one row per requested id plus the tag-row page and a sentinel."]
fn maximum_sql_rows(requested: usize, limit: PageLimit) -> Result<Value, StorageError> {
    let maximum_sql_rows = requested
        .saturating_add(super::checked_page_rows(limit.rows())?)
        .saturating_add(1);
    Ok(Value::Integer(i64::try_from(maximum_sql_rows).map_err(
        StorageError::invalid_because("metadata batch size overflowed"),
    )?))
}

impl SqliteReadView {
    #[doc = r" Reads a bounded metadata batch while preserving request order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns query/cursor or resource-limit errors when the request cannot be covered, and adapter or corruption errors when retained evidence cannot be read."]
    pub fn metadata_batch(
        &self,
        ids: &[String],
        limit: PageLimit,
    ) -> Result<Vec<Option<MetadataRecord>>, StorageError> {
        validate_batch_keys(ids.len(), limit, "metadata batch rows")?;
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let (requested, mut values) = requested_text_values(ids)?;
        values.push(maximum_sql_rows(ids.len(), limit)?);
        let sql = format!(
            "WITH requested(ordinal, id) AS (VALUES {requested}) SELECT requested.ordinal, m.id, m.kind, m.version, m.value, m.revision, t.tag FROM requested LEFT JOIN metadata m ON m.id = requested.id LEFT JOIN metadata_tags t ON t.metadata_id = m.id ORDER BY requested.ordinal, t.tag LIMIT ?"
        );
        let mut statement = self
            .connection
            .prepare(&sql)
            .map_err(|error| map_sql_error("preparing metadata batch", error))?;
        let rows = statement
            .query_map(params_from_iter(values), decode_metadata_batch_row)
            .map_err(|error| map_sql_error("querying metadata batch", error))?;
        let mut items = vec![None; ids.len()];
        let mut tag_rows = 0_u64;
        for row in rows {
            let row = row.map_err(|error| map_sql_error("reading metadata batch", error))?;
            let item = items.get_mut(row.ordinal).ok_or_else(|| {
                StorageError::Corruption("metadata batch returned an invalid ordinal".to_owned())
            })?;
            if item.is_none()
                && let Some(record) = row.record
            {
                *item = Some(record);
            }
            if let Some(tag) = row.tag {
                tag_rows = tag_rows.saturating_add(1);
                if tag_rows > u64::from(limit.rows()) {
                    return Err(StorageError::LimitExceeded {
                        resource: "metadata tag rows",
                        maximum: u64::from(limit.rows()),
                        actual: tag_rows,
                    });
                }
                let record = item.as_mut().ok_or_else(|| {
                    StorageError::Corruption(
                        "metadata tag is joined without a metadata record".to_owned(),
                    )
                })?;
                record.tags.push(tag);
            }
        }
        Ok(items)
    }

    #[doc = r" Reads a bounded keyset page of metadata carrying one exact tag."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns query/cursor or resource-limit errors when the request cannot be covered, and adapter or corruption errors when retained evidence cannot be read."]
    pub fn metadata_by_tag(
        &self,
        tag: &str,
        cursor: Option<&MetadataCursor>,
        limit: PageLimit,
    ) -> Result<Page<MetadataRecord, MetadataCursor>, StorageError> {
        if tag.is_empty() {
            return Err(StorageError::InvalidInput(
                "metadata tag cannot be empty".to_owned(),
            ));
        }
        if cursor.is_some_and(|cursor| {
            cursor.root_id != self.root.root_id
                || cursor.data_revision != self.root.data_revision
                || cursor.tag != tag
        }) {
            return Err(StorageError::stale_cursor("metadata by tag"));
        }
        let after = cursor.map_or("", |cursor| cursor.last_id.as_str());
        let mut statement = self.connection.prepare_cached(
            "SELECT metadata_id FROM metadata_tags WHERE tag = ?1 AND metadata_id > ?2 ORDER BY metadata_id LIMIT ?3",
        ).map_err(|error| map_sql_error("preparing metadata tag page", error))?;
        let mut ids = statement
            .query_map(
                params![tag, after, crate::read::fetch_limit(limit.rows())],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("querying metadata tag page", error))?
            .collect::<Result<Vec<String>, _>>()
            .map_err(|error| map_sql_error("reading metadata tag page", error))?;
        let has_more = ids.len() > super::checked_page_rows(limit.rows())?;
        ids.truncate(super::checked_page_rows(limit.rows())?);
        let items = self
            .metadata_batch(&ids, limit)?
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                StorageError::Corruption(
                    "metadata tag index references a missing metadata record".to_owned(),
                )
            })?;
        let next = if has_more {
            items.last().map(|record| MetadataCursor {
                root_id: self.root.root_id,
                data_revision: self.root.data_revision,
                tag: tag.to_owned(),
                last_id: record.id.clone(),
            })
        } else {
            None
        };
        Ok(Page { items, next })
    }
}
