#![doc = r" Reads of journal issues for review."]

use super::{
    Connection, JournalIssue, JournalIssueFilter, JournalIssueKind, Page, PageLimit, ReviewCursor,
    Row, SqliteReadView, StorageError, check_cursor, page, params, sql,
};
use rusqlite::OptionalExtension as _;

#[doc = r" Stored issue codes and the kind each reports; every other code is `Failed`."]
const ISSUE_KIND_CODES: [(i64, JournalIssueKind); 9] = [
    (1, JournalIssueKind::StatementReview),
    (2, JournalIssueKind::Skipped),
    (3, JournalIssueKind::NeedsReview),
    (9, JournalIssueKind::NeedsReview),
    (5, JournalIssueKind::LiquidNeedsEvidence),
    (7, JournalIssueKind::LiquidAccountReview),
    (8, JournalIssueKind::LiquidNeedsReview),
    (11, JournalIssueKind::ManagedBalanceReview),
    (
        crate::ISSUE_CODE_METADATA_REVIEW,
        JournalIssueKind::NeedsReview,
    ),
];

fn issue_kind_sql() -> String {
    let arms = ISSUE_KIND_CODES
        .iter()
        .map(|(code, kind)| format!("WHEN {code} THEN '{}'", kind.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "CASE code {arms} ELSE '{}' END",
        JournalIssueKind::Failed.as_str()
    )
}

#[doc = r" Filter clause binding the kind as ?4, the connection blob as ?5 and its text as ?6."]
fn filter_sql() -> String {
    format!(
        "(?4 IS NULL OR ({kind})=?4) AND (?5 IS NULL OR connection_id=?5 OR (connection_id IS NULL AND unit_kind={statement} \
         AND EXISTS(SELECT 1 FROM statement_heads h JOIN statement_events e ON e.id=h.id AND e.revision=h.revision \
         JOIN statement_files f ON f.id=e.archive_id WHERE h.id=CAST(unit_key AS TEXT) AND f.wallet_id=?6)))",
        kind = issue_kind_sql(),
        statement = crate::UNIT_KIND_STATEMENT_EVENT,
    )
}

fn issue_from_row(connection: &Connection, row: &Row<'_>) -> Result<JournalIssue, StorageError> {
    let (connection_id, statement_source) = issue_source(connection, row)?;
    Ok(JournalIssue {
        id: row.get(0).map_err(sql)?,
        event_id: row
            .get::<_, Option<String>>(6)
            .map_err(sql)?
            .map(|id| {
                clams_source::EventId::new(&id)
                    .map_err(StorageError::corrupt_because("invalid issue event ID"))
            })
            .transpose()?,
        kind: row.get(1).map_err(sql)?,
        connection_id,
        statement_source,
        bytes: row.get(2).map_err(sql)?,
    })
}

fn issue_source(
    connection: &Connection,
    row: &Row<'_>,
) -> Result<(Option<clams_ledger::ConnectionId>, Option<String>), StorageError> {
    let native = row
        .get::<_, Option<Vec<u8>>>(3)
        .map_err(sql)?
        .as_deref()
        .map(crate::codec::decode_connection)
        .transpose()?;
    if row.get::<_, i64>(4).map_err(sql)? != crate::UNIT_KIND_STATEMENT_EVENT {
        return Ok((native, None));
    }
    let key: Vec<u8> = row.get(5).map_err(sql)?;
    let metadata: Option<(String, String)> = connection.query_row(
        "SELECT f.wallet_id,f.source FROM statement_heads h JOIN statement_events e ON e.id=h.id AND e.revision=h.revision JOIN statement_files f ON f.id=e.archive_id WHERE h.id=CAST(?1 AS TEXT)",
        [key], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional().map_err(sql)?;
    let Some((wallet, source)) = metadata else {
        return Ok((native, None));
    };
    let connection = match native {
        Some(id) => id,
        None => wallet.parse().map_err(StorageError::corrupt_because(
            "statement issue connection identity is invalid",
        ))?,
    };
    Ok((Some(connection), Some(source)))
}

fn issue_select() -> String {
    format!(
        "SELECT issue_key,{},detail,connection_id,unit_kind,unit_key,event_id FROM issues",
        issue_kind_sql()
    )
}

impl SqliteReadView {
    #[doc = r" Looks up one stored journal issue."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter access errors or corruption errors if the committed record cannot be read or decoded."]
    pub fn journal_issue(&self, id: &str) -> Result<Option<JournalIssue>, StorageError> {
        record_at(
            &self.connection,
            &format!("{} WHERE issue_key=?1", issue_select()),
            &[&id],
            |row| issue_from_row(&self.connection, row),
        )
    }

    #[doc = r" Pages the stored journal issues in stable identity order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns query/cursor or resource-limit errors when the request cannot be covered, and adapter or corruption errors when retained evidence cannot be read."]
    pub fn journal_issues(
        &self,
        cursor: Option<&ReviewCursor<String>>,
        limit: PageLimit,
    ) -> Result<Page<JournalIssue, ReviewCursor<String>>, StorageError> {
        self.journal_issues_filtered(cursor, limit, JournalIssueFilter::default())
    }

    #[doc = r" Pages the stored journal issues the filter keeps, in stable identity order."]
    #[doc = r""]
    #[doc = r" The filter applies before paging, so every page but the last is full."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors of [`Self::journal_issues`]."]
    pub fn journal_issues_filtered(
        &self,
        cursor: Option<&ReviewCursor<String>>,
        limit: PageLimit,
        filter: JournalIssueFilter,
    ) -> Result<Page<JournalIssue, ReviewCursor<String>>, StorageError> {
        check_cursor(self, cursor, "journal_issues")?;
        let after = cursor.map_or("", |cursor| cursor.after.as_str());
        let mut statement = self
            .connection
            .prepare(&format!(
                "SELECT * FROM ({select} WHERE length(CAST(issue_key AS BLOB)) = ?1 AND issue_key > ?2 AND {filter} ORDER BY issue_key LIMIT ?3) \
                 UNION ALL SELECT * FROM ({select} WHERE length(CAST(issue_key AS BLOB)) > ?1 AND {filter} ORDER BY length(CAST(issue_key AS BLOB)),issue_key LIMIT ?3) LIMIT ?3",
                select = issue_select(),
                filter = filter_sql()
            ))
            .map_err(sql)?;
        let mut rows = statement
            .query(params![
                after.len(),
                after,
                u64::from(limit.rows()) + 1,
                filter.kind.map(JournalIssueKind::as_str),
                filter
                    .connection
                    .map(|connection| crate::codec::connection_blob(connection).to_vec()),
                filter.connection.map(|connection| connection.to_string()),
            ])
            .map_err(sql)?;
        page(self, "journal_issues", limit, &mut rows, |row| {
            let record = issue_from_row(&self.connection, row)?;
            let key = record.id.clone();
            Ok((record, key))
        })
    }
}

fn record_at<T>(
    connection: &Connection,
    query: &str,
    key: &[&dyn rusqlite::ToSql],
    read: impl FnOnce(&Row<'_>) -> Result<T, StorageError>,
) -> Result<Option<T>, StorageError> {
    let mut statement = connection.prepare(query).map_err(sql)?;
    let mut rows = statement
        .query(rusqlite::params_from_iter(key.iter().copied()))
        .map_err(sql)?;
    rows.next()
        .map_err(sql)?
        .map(|row| {
            let record = read(row)?;
            Ok(record)
        })
        .transpose()
}
