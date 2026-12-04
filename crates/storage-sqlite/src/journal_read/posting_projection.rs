#![doc = r" Posting-only reconstruction for a preselected whole-journal page."]

use super::SelectedJournal;
use crate::api::StorageError;
use crate::api::journal::JournalPostingProjection;
use crate::codec::{decode_timestamp, map_sql_error};
use clams_ledger::{AccountId, JournalId, LineId};
use rusqlite::{Connection, params};

pub(super) fn append(
    connection: &Connection,
    selected: &SelectedJournal,
    linked: &[(LineId, AccountId)],
    custody: &[(LineId, AccountId)],
    items: &mut Vec<JournalPostingProjection>,
) -> Result<(), StorageError> {
    let journal_id = JournalId::new(&selected.candidate.id)
        .map_err(StorageError::corrupt_because("invalid selected journal ID"))?;
    let start = items.len();
    append_projection_rows(
        connection,
        selected,
        &journal_id,
        start,
        linked,
        custody,
        items,
    )
}

fn append_projection_rows(
    connection: &Connection,
    selected: &SelectedJournal,
    journal_id: &JournalId,
    start: usize,
    linked: &[(LineId, AccountId)],
    custody: &[(LineId, AccountId)],
    items: &mut Vec<JournalPostingProjection>,
) -> Result<(), StorageError> {
    let metadata = &selected.metadata;
    let expected_rows = selected.candidate.rows;
    let sql = "SELECT j.timestamp_seconds,j.timestamp_nanos,l.line_id,p.account_id,i.connection_id,i.kind,i.provider_key,p.asset_id,p.side,p.amount_mantissa,p.precision,p.role FROM journals j JOIN postings p ON p.journal_key=j.journal_key JOIN instruments i ON i.instrument_key=p.instrument_key JOIN posting_lines l ON l.line_key=p.line_key WHERE j.journal_id=?1 ORDER BY l.line_id";
    let mut statement = connection
        .prepare_cached(sql)
        .map_err(|error| map_sql_error("preparing journal posting projection", error))?;
    let mut rows = statement
        .query(params![journal_id.as_str()])
        .map_err(|error| map_sql_error("querying journal posting projection", error))?;
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading journal posting projection", error))?
    {
        if appended_rows(items, start)? >= expected_rows {
            return Err(StorageError::Corruption(
                "journal posting count exceeds verified index".to_owned(),
            ));
        }
        let seconds = row
            .get(0)
            .map_err(|error| map_sql_error("decoding posting timestamp", error))?;
        let nanos = row
            .get(1)
            .map_err(|error| map_sql_error("decoding posting timestamp", error))?;
        let posting = crate::journal::decode_posting(row, 2)
            .map_err(|error| StorageError::Corruption(error.to_string()))?;
        let linked = linked
            .iter()
            .find(|(line, _)| line == posting.line_id())
            .map(|(_, account)| *account);
        let custodial = custody
            .iter()
            .find(|(line, _)| line == posting.line_id())
            .map(|(_, account)| *account);
        let effective_account_id = metadata
            .adjustments_for(journal_id)
            .find(|adjustment| &adjustment.line_id == posting.line_id())
            .map_or_else(
                || custodial.or(linked).unwrap_or_else(|| posting.account_id()),
                |adjustment| adjustment.account_id,
            );
        items.push(JournalPostingProjection {
            journal_id: journal_id.clone(),
            timestamp: decode_timestamp(seconds, nanos, "journal posting timestamp")?,
            kind: selected.candidate.kind.clone(),
            posting,
            effective_account_id,
            excluded: metadata.excluded,
            btc_fiat_override: metadata.btc_fiat_override.clone(),
        });
    }
    if appended_rows(items, start)? != expected_rows {
        return Err(StorageError::Corruption(
            "journal posting count differs from verified index".to_owned(),
        ));
    }
    Ok(())
}

fn appended_rows(items: &[JournalPostingProjection], start: usize) -> Result<u64, StorageError> {
    let count = items.len().checked_sub(start).ok_or_else(|| {
        StorageError::Corruption("journal posting output range is invalid".to_owned())
    })?;
    u64::try_from(count)
        .map_err(|error| StorageError::backend("counting journal posting projections", error))
}
