#![doc = r" Report pages of journals with their effective postings."]

use crate::api::StorageError;
use crate::api::journal::{
    JournalEvent, JournalReportCursor, JournalReportPage, JournalReportQuery,
};
use crate::codec::{account_blob, asset_blob, connection_blob};
use crate::journal_members::{MemberColumn, MemberWalk, member_driver};
use clams_ledger::JournalId;
use rusqlite::types::Value;

use super::SqliteJournalRead;
use super::candidate_decode::{
    read_candidates, sort_and_deduplicate_report_candidates, validate_overlay,
};
use super::errors::limit;
use super::query_identity::{
    add_account_clause, add_asset_membership_clause, add_time_window_clauses, report_query_digest,
};
use super::{Candidate, checked_u64_length, checked_usize};

impl SqliteJournalRead<'_> {
    #[doc = r" Reads one bounded report-order page using `(timestamp, journal_id)`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for invalid report bounds or a cursor from another snapshot, an"]
    #[doc = r" oversized journal, invalid metadata, or storage read failures."]
    pub fn report_page(
        &self,
        query: &JournalReportQuery,
    ) -> Result<JournalReportPage, StorageError> {
        query
            .validate()
            .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
        let digest = report_query_digest(query)?;
        if let Some(cursor) = &query.after {
            self.validate_report_cursor(cursor, &digest)?;
        }
        let maximum = self.limits.max_journals.saturating_add(1);
        let (sql, values) = report_sql(query, maximum);
        let mut candidates = read_candidates(self.view, &sql, &values, "journal report page")?;
        if query.account_id.is_some() && query.connection_id.is_none() {
            candidates.extend(self.report_account_adjustment_candidates(query, maximum)?);
            sort_and_deduplicate_report_candidates(&mut candidates);
        }
        self.report_candidates_page(candidates, digest)
    }

    fn report_candidates_page(
        &self,
        mut candidates: Vec<Candidate>,
        digest: String,
    ) -> Result<JournalReportPage, StorageError> {
        let candidate_count =
            checked_u64_length(candidates.len(), "counting journal report candidates")?;
        let has_extra = candidate_count > self.limits.max_journals;
        candidates.truncate(checked_usize(
            self.limits.max_journals,
            "converting journal report page limit",
        )?);
        let ids = candidates
            .iter()
            .map(|candidate| {
                JournalId::new(&candidate.id).map_err(|error| {
                    StorageError::Corruption(format!("invalid indexed journal identity: {error}"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let metadata = self.metadata_many(&self.details(&ids)?)?;
        let accepted = self.accept_report_prefix(&candidates)?;
        let accepted_ids = ids.get(..accepted).ok_or_else(|| {
            StorageError::Corruption("journal report accepted range is invalid".to_owned())
        })?;
        let journals = self.groups(accepted_ids)?;
        let details = self.details(accepted_ids)?;
        let mut linked = self.linked_accounts(accepted_ids)?;
        let mut items = Vec::with_capacity(accepted);
        for (((candidate, journal), metadata), detail) in candidates
            .iter()
            .take(accepted)
            .zip(journals)
            .zip(metadata.into_iter().take(accepted))
            .zip(details)
        {
            let journal = journal.ok_or_else(|| {
                StorageError::Corruption("selected report journal disappeared".to_owned())
            })?;
            let metadata = metadata.unwrap_or_else(|| {
                crate::api::event_metadata::EventMetadata::empty(candidate.event_id.clone())
            });
            let detail = detail.ok_or_else(|| {
                StorageError::Corruption("selected report journal origin disappeared".to_owned())
            })?;
            if !self.raw_source {
                validate_overlay(&journal, &metadata)?;
            }
            items.push(JournalEvent {
                linked_accounts: linked.remove(journal.id()).unwrap_or_default(),
                journal,
                kind: candidate.kind.clone(),
                metadata,
                origin: detail.origin,
            });
        }
        let more = has_extra || accepted < candidates.len();
        let next = if more {
            let last = candidates.get(accepted.saturating_sub(1)).ok_or_else(|| {
                StorageError::Corruption("journal report continuation lost its key".to_owned())
            })?;
            Some(JournalReportCursor {
                root_id: self.view.root.root_id,
                instance_epoch: self.view.root.instance_epoch,
                generation: self.generation,
                metadata_revision: self.view.root.journal_metadata_revision,
                query_digest: digest,
                timestamp_seconds: last.seconds,
                timestamp_nanos: last.nanos,
                journal_id: last.id.clone(),
            })
        } else {
            None
        };
        Ok(JournalReportPage { items, next })
    }

    fn accept_report_prefix(&self, candidates: &[Candidate]) -> Result<usize, StorageError> {
        let mut accepted = 0_usize;
        let mut rows = 0_u64;
        for candidate in candidates {
            let next_rows = rows.checked_add(candidate.rows).ok_or_else(|| {
                StorageError::Corruption("journal report row count overflow".to_owned())
            })?;
            if next_rows > self.limits.max_rows {
                break;
            }
            rows = next_rows;
            accepted = accepted.checked_add(1).ok_or_else(|| {
                StorageError::Corruption("journal report count overflow".to_owned())
            })?;
        }
        if accepted == 0
            && let Some(first) = candidates.first()
        {
            return Err(limit(
                "journal report page rows",
                self.limits.max_rows,
                first.rows,
            ));
        }
        Ok(accepted)
    }
}

const REPORT_KEY_COLUMNS: &str = "j.timestamp_seconds,j.timestamp_nanos,j.journal_id";

fn report_sql(query: &JournalReportQuery, maximum: u64) -> (String, Vec<Value>) {
    let mut values = Vec::<Value>::new();
    let driver = report_driver(query, &mut values);
    let mut clauses = Vec::new();
    add_time_window_clauses(
        query.time_from,
        query.time_to,
        "j",
        &mut values,
        &mut clauses,
    );
    add_account_clause(
        query.account_id,
        query.connection_id.is_some(),
        &mut values,
        &mut clauses,
    );
    if query.connection_id.is_some() || query.account_id.is_some() || query.asset_ids.len() != 1 {
        add_asset_membership_clause(&query.asset_ids, &mut values, &mut clauses);
    }
    if let Some(cursor) = &query.after {
        let clause = report_cursor_clause(cursor, &mut values);
        clauses.push(clause);
    }
    if clauses.is_empty() {
        clauses.push("1".to_owned());
    }
    values.push(Value::Integer(i64::try_from(maximum).unwrap_or(i64::MAX)));
    let limit_parameter = values.len();
    let sql = format!("SELECT j.journal_id,j.timestamp_seconds,j.timestamp_nanos,j.kind,j.row_count,j.canonical_entity_id
         FROM {driver}
         WHERE {}
         ORDER BY {REPORT_KEY_COLUMNS}
         LIMIT ?{limit_parameter}", clauses.join(" AND "));
    (sql, values)
}

#[doc = r" Chooses the narrowest member driver: the connection, the account, or a single asset."]
fn report_driver(query: &JournalReportQuery, values: &mut Vec<Value>) -> String {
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
    } else {
        "journals j".to_owned()
    }
}

#[doc = r" Builds the report keyset continuation clause after `cursor`."]
fn report_cursor_clause(cursor: &JournalReportCursor, values: &mut Vec<Value>) -> String {
    values.push(Value::Integer(cursor.timestamp_seconds));
    let seconds = values.len();
    values.push(Value::Integer(i64::from(cursor.timestamp_nanos)));
    let nanos = values.len();
    values.push(Value::Text(cursor.journal_id.clone()));
    let id = values.len();
    format!("({REPORT_KEY_COLUMNS})>(?{seconds},?{nanos},?{id})")
}
