#![doc = r" Reads of statement archives, originals, source rows and event history."]

use super::{
    archive_at, decode, event_at, event_at_revision, sql, valid_archive_key, valid_event_key,
    validate_event,
};
use crate::api::statement::StatementCursor;
use crate::api::{Page, PageLimit, StorageError};
use clams_journal::statement::{StatementArchiveRecord, StatementEventRecord, StatementSourceRow};
use clams_ledger::Revision;
use rusqlite::{OptionalExtension, params};
impl crate::SqliteReadView {
    #[doc = r" Reads one immutable file's metadata."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed state or adapter errors."]
    pub fn statement_archive(
        &self,
        id: &str,
    ) -> Result<Option<StatementArchiveRecord>, StorageError> {
        archive_at(&self.connection, id)
    }
    #[doc = r" Reads the first retained policy for a connection, which owns its statement network."]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter or malformed archive errors."]
    pub fn first_statement_archive(
        &self,
        connection: clams_ledger::ConnectionId,
    ) -> Result<Option<StatementArchiveRecord>, StorageError> {
        let id: Option<String> = self
            .connection
            .query_row(
                "SELECT id FROM statement_files WHERE wallet_id=?1 ORDER BY revision,id LIMIT 1",
                [crate::codec::connection_blob(connection)],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql)?;
        match id {
            Some(id) => self.statement_archive(&id),
            None => Ok(None),
        }
    }
    #[doc = r" Reads the exact original bytes of one file."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed state or adapter errors."]
    pub fn statement_original(&self, id: &str) -> Result<Option<Vec<u8>>, StorageError> {
        valid_archive_key(id)?;
        self.connection
            .query_row("SELECT file FROM statement_files WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql)
    }
    #[doc = r" Reads up to `limit` parsed rows of one file after `after_row`, in row order."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed state or adapter errors."]
    pub fn statement_source_rows(
        &self,
        id: &str,
        after_row: u64,
        limit: std::num::NonZeroU32,
    ) -> Result<Vec<StatementSourceRow>, StorageError> {
        valid_archive_key(id)?;
        let mut statement = self
            .connection
            .prepare_cached("SELECT row_number,ambiguous,record FROM statement_rows WHERE file_id=?1 AND row_number>?2 ORDER BY row_number LIMIT ?3")
            .map_err(sql)?;
        let rows = statement
            .query_map(params![id, after_row, limit.get()], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            })
            .map_err(sql)?;
        let mut decoded = Vec::new();
        for row in rows {
            let (row_number, ambiguous, tagged) = row.map_err(sql)?;
            let (encoding, payload) = clams_source::RecordEncoding::decode_tagged(&tagged)
                .ok_or_else(|| {
                    StorageError::Corruption("missing or invalid statement row encoding tag".into())
                })?;
            if encoding != clams_source::RecordEncoding::OpaqueBytes {
                return Err(StorageError::Corruption(
                    "unexpected statement row encoding tag".into(),
                ));
            }
            decoded.push(StatementSourceRow {
                row_number,
                ambiguous,
                record: payload.to_vec(),
            });
        }
        Ok(decoded)
    }
    #[doc = r" Reads one current interpretation."]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed state or adapter errors."]
    pub fn statement_event(&self, id: &str) -> Result<Option<StatementEventRecord>, StorageError> {
        event_at(&self.connection, id)
    }
    #[doc = r" Reads one exact immutable interpretation revision."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid identities or revisions and returns malformed state or adapter errors."]
    pub fn statement_event_at_revision(
        &self,
        id: &str,
        revision: Revision,
    ) -> Result<Option<StatementEventRecord>, StorageError> {
        event_at_revision(&self.connection, id, revision)
    }
    #[doc = r" Pages current interpretations."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects stale cursors and excessive pages."]
    pub fn statement_events(
        &self,
        cursor: Option<&StatementCursor>,
        limit: PageLimit,
    ) -> Result<Page<StatementEventRecord, StatementCursor>, StorageError> {
        page(self, None, cursor, limit)
    }
    #[doc = r" Pages immutable interpretations of one event in ascending revision order."]
    #[doc = r" With no cursor, the first item is its earliest retained interpretation."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects stale cursors and excessive pages."]
    pub fn statement_event_history(
        &self,
        id: &str,
        cursor: Option<&StatementCursor>,
        limit: PageLimit,
    ) -> Result<Page<StatementEventRecord, StatementCursor>, StorageError> {
        valid_event_key(id)?;
        page(self, Some(id), cursor, limit)
    }
}
fn page(
    view: &crate::SqliteReadView,
    id: Option<&str>,
    cursor: Option<&StatementCursor>,
    limit: PageLimit,
) -> Result<Page<StatementEventRecord, StatementCursor>, StorageError> {
    let binding = id.map_or_else(
        || "statement-events".into(),
        |id| format!("statement-history:{id}"),
    );
    if cursor.is_some_and(|c| !cursor_is_current(view, c, &binding)) {
        return Err(StorageError::stale_cursor("statement"));
    }
    let query = if id.is_some() {
        "SELECT e.id,e.revision,e.archive_id,e.record FROM statement_events e WHERE e.id=?3 AND (e.id,e.revision)>(?1,?2) ORDER BY e.id,e.revision LIMIT ?4"
    } else {
        "SELECT e.id,e.revision,e.archive_id,e.record FROM statement_heads h CROSS JOIN statement_events e ON e.id=h.id AND e.revision=h.revision WHERE h.id>?1 AND ?2>=0 AND ?3 IS NOT NULL ORDER BY h.id LIMIT ?4"
    };
    let mut statement = view.connection.prepare(query).map_err(sql)?;
    let mut rows = statement
        .query(params![
            cursor.map_or("", |c| c.after_id.as_str()),
            cursor.map_or(0, |c| c.after_revision.0),
            id.unwrap_or(""),
            u64::from(limit.rows()) + 1
        ])
        .map_err(sql)?;
    let maximum = crate::read::checked_page_rows(limit.rows())?;
    let mut items = Vec::new();
    let mut more = false;
    while let Some(row) = rows.next().map_err(sql)? {
        if items.len() == maximum {
            more = true;
            break;
        }
        items.push(decode_row(row)?);
    }
    let next = if more {
        items.last().map(|r| StatementCursor {
            root_id: view.root.root_id,
            revision: view.root.data_revision,
            query: binding,
            after_id: r.event.id.clone(),
            after_revision: r.revision,
        })
    } else {
        None
    };
    Ok(Page { items, next })
}
fn cursor_is_current(view: &crate::SqliteReadView, c: &StatementCursor, binding: &str) -> bool {
    c.root_id == view.root.root_id
        && c.revision == view.root.data_revision
        && c.query == binding
        && c.after_id.len() <= clams_journal::statement::MAX_STATEMENT_EVENT_ID_BYTES
        && i64::try_from(c.after_revision.0).is_ok()
}
#[doc = "Decodes a page row's event record and checks it against the row's indexed columns."]
fn decode_row(row: &rusqlite::Row<'_>) -> Result<StatementEventRecord, StorageError> {
    let record: StatementEventRecord = decode(&row.get::<_, Vec<u8>>(3).map_err(sql)?)?;
    validate_event(
        &record,
        &row.get::<_, String>(0).map_err(sql)?,
        row.get(1).map_err(sql)?,
        &row.get::<_, String>(2).map_err(sql)?,
    )?;
    Ok(record)
}

impl crate::SqliteStorage {
    #[doc = "Loads accepted Bitcoin statement inputs for the selected transactions of one wallet in bounded SQL batches."]
    #[doc = "# Errors"]
    #[doc = "Returns database and malformed-state errors."]
    pub fn statement_bitcoin_transactions(
        &self,
        wallet: clams_ledger::ConnectionId,
        txids: &[bitcoin::Txid],
    ) -> Result<Vec<clams_journal::statement::StatementBitcoinTransaction>, StorageError> {
        let mut transactions = Vec::new();
        for batch in txids.chunks(crate::codec::SQLITE_VARIABLE_CHUNK) {
            let keys = crate::codec::placeholders(batch.len());
            let mut query = self.connection.prepare_cached(&format!(
                "SELECT e.id,e.revision,e.archive_id,e.record FROM statement_heads h JOIN statement_events e ON e.id=h.id AND e.revision=h.revision WHERE h.id IN ({keys})"
            )).map_err(sql)?;
            let ids = batch.iter().map(|id| format!("{wallet}:{id}"));
            let mut rows = query.query(rusqlite::params_from_iter(ids)).map_err(sql)?;
            while let Some(row) = rows.next().map_err(sql)? {
                if let clams_journal::statement::StatementDisposition::Onchain(facts) =
                    decode_row(row)?.event.disposition
                {
                    transactions.push(facts);
                }
            }
        }
        Ok(transactions)
    }

    #[doc = "Reads the accepted Bitcoin statement facts for a connection transaction."]
    #[doc = "# Errors"]
    #[doc = "Returns database and malformed-state errors."]
    pub fn statement_bitcoin_transaction(
        &self,
        wallet: clams_ledger::ConnectionId,
        txid: bitcoin::Txid,
    ) -> Result<Option<clams_journal::statement::StatementBitcoinTransaction>, StorageError> {
        use clams_journal::statement::StatementDisposition;
        Ok(
            event_at(&self.connection, &format!("{wallet}:{txid}"))?.and_then(|record| {
                if let StatementDisposition::Onchain(transaction) = record.event.disposition {
                    Some(transaction)
                } else {
                    None
                }
            }),
        )
    }
}
