#![doc = r" SQL selection of journal page candidates for a query."]

use crate::api::StorageError;
use crate::api::journal::{JournalPageCursor, JournalPageOrder, JournalPageQuery};
use crate::codec::{account_blob, asset_blob, connection_blob, map_sql_error};
use crate::journal_members::{MemberColumn, MemberWalk, member_driver};
use rusqlite::types::Value;

use super::Candidate;
use super::SqliteJournalRead;
use super::candidate_decode::{
    CANDIDATE_COLUMNS, read_candidates, sort_and_deduplicate_candidates,
};
use super::query_identity::{
    add_account_clause, add_amount_clause, add_asset_membership_clause, add_kind_clauses,
    add_time_window_clauses,
};

impl SqliteJournalRead<'_> {
    pub(super) fn selective_tag<'a>(
        &self,
        query: &'a JournalPageQuery,
    ) -> Result<Option<&'a str>, StorageError> {
        if query.account_id.is_some()
            || query.connection_id.is_some()
            || !query.asset_ids.is_empty()
        {
            return Ok(None);
        }
        for tag in &query.tags {
            let count: u64 = self.view.connection.query_row(
                "SELECT COUNT(*) FROM (SELECT 1 FROM main.event_metadata_tags INDEXED BY event_metadata_tags_tag WHERE tag=?1 LIMIT 257)",
                [tag], |row| row.get(0),
            ).map_err(|error| map_sql_error("probing selective journal tags", error))?;
            if count <= 256 {
                return Ok(Some(tag));
            }
        }
        Ok(None)
    }

    pub(super) fn page_candidates(
        &self,
        query: &JournalPageQuery,
        maximum: u64,
        driven_tag: Option<&str>,
    ) -> Result<Vec<Candidate>, StorageError> {
        let (sql, values) = page_sql(&self.view.connection, query, maximum, driven_tag)?;
        let mut candidates = read_candidates(self.view, &sql, &values, "journal page")?;
        if query.account_id.is_some() && query.connection_id.is_none() {
            candidates.extend(self.account_adjustment_candidates(query, maximum)?);
            sort_and_deduplicate_candidates(&mut candidates, query.order);
        }
        candidates.truncate(usize::try_from(maximum).unwrap_or(usize::MAX));
        Ok(candidates)
    }
}

const PAGE_KEY_COLUMNS: &str = "j.timestamp_seconds,j.timestamp_nanos,j.kind,j.journal_id";

fn page_driver(
    query: &JournalPageQuery,
    driven_tag: Option<&str>,
    values: &mut Vec<Value>,
) -> String {
    let walk = MemberWalk::for_page(query.after.is_some());
    if let Some(connection) = query.connection_id {
        member_driver(
            MemberColumn::Connection,
            connection_blob(connection),
            walk,
            values,
        )
    } else if let Some(account) = query.account_id {
        member_driver(MemberColumn::Account, account_blob(account), walk, values)
    } else if let [asset] = query.asset_ids.as_slice() {
        member_driver(MemberColumn::Asset, asset_blob(*asset), walk, values)
    } else if let Some(tag) = driven_tag {
        values.push(Value::Text(tag.to_owned()));
        "main.event_metadata_tags t INDEXED BY event_metadata_tags_tag CROSS JOIN journals j ON j.canonical_entity_id=t.event_id AND t.tag=?1".to_owned()
    } else {
        "journals j".to_owned()
    }
}

fn page_sql(
    connection: &rusqlite::Connection,
    query: &JournalPageQuery,
    maximum: u64,
    driven_tag: Option<&str>,
) -> Result<(String, Vec<Value>), StorageError> {
    let (comparison, order) = match query.order {
        JournalPageOrder::Ascending => (">", "ASC"),
        JournalPageOrder::Descending => ("<", "DESC"),
    };
    let mut values = Vec::<Value>::new();
    let driver = page_driver(query, driven_tag, &mut values);
    let mut clauses = Vec::new();
    add_time_window_clauses(
        query.time_from,
        query.time_to,
        "j",
        &mut values,
        &mut clauses,
    );
    add_kind_clauses(
        query.kind.as_deref(),
        &query.exclude_kinds,
        &mut values,
        &mut clauses,
    );
    if let Some(event_id) = &query.event_id {
        values.push(Value::Text(event_id.clone()));
        clauses.push(format!("j.canonical_entity_id=?{}", values.len()));
    }
    add_account_clause(
        query.account_id,
        query.connection_id.is_some(),
        &mut values,
        &mut clauses,
    );
    if query.connection_id.is_some() || query.account_id.is_some() || query.asset_ids.len() != 1 {
        add_asset_membership_clause(&query.asset_ids, &mut values, &mut clauses);
    }
    add_amount_clause(
        connection,
        query.min_amount,
        query.max_amount,
        &mut values,
        &mut clauses,
    )?;
    if let Some(cursor) = &query.after {
        let clause = cursor_clause(cursor, comparison, &mut values);
        clauses.push(clause);
    }
    if clauses.is_empty() {
        clauses.push("1".to_owned());
    }
    values.push(Value::Integer(i64::try_from(maximum).unwrap_or(i64::MAX)));
    let limit_parameter = values.len();
    let ordered_columns = format!(
        "{} {order}",
        PAGE_KEY_COLUMNS.replace(',', &format!(" {order},"))
    );
    let sql = format!(
        "SELECT {CANDIDATE_COLUMNS}
         FROM {driver}
         WHERE {}
         ORDER BY {}
         LIMIT ?{limit_parameter}",
        clauses.join(" AND "),
        ordered_columns
    );
    Ok((sql, values))
}

#[doc = r" Builds the keyset continuation clause after `cursor`."]
fn cursor_clause(cursor: &JournalPageCursor, comparison: &str, values: &mut Vec<Value>) -> String {
    values.push(Value::Integer(cursor.timestamp_seconds));
    let seconds = values.len();
    values.push(Value::Integer(i64::from(cursor.timestamp_nanos)));
    let nanos = values.len();
    values.push(Value::Text(cursor.kind.clone()));
    let kind = values.len();
    values.push(Value::Text(cursor.journal_id.clone()));
    let id = values.len();
    format!("({PAGE_KEY_COLUMNS}) {comparison} (?{seconds},?{nanos},?{kind},?{id})")
}
