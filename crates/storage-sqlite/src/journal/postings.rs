#![doc = "Per-journal frame bounds and the posting rows of one stored journal."]

use std::collections::HashMap;

use clams_journal::JournalEnvelope;
use clams_journal::artifact::ArtifactError;
use clams_journal::frame::JournalFrameLimits;
use clams_ledger::{EntrySide, PostingRole};
use rusqlite::{Connection, Statement, params};

#[doc = "Frame bounds the stored journal codec requires for one envelope."]
pub(crate) const FRAME_LIMITS: JournalFrameLimits = JournalFrameLimits {
    max_frame_bytes: 8 * 1024 * 1024,
    max_postings: 4096,
    max_string_bytes: 8 * 1024 * 1024,
};

#[doc = "Writes the postings of one journal under its key."]
#[doc = ""]
#[doc = "`lines` remembers a line id only once that line already existed, so shared lines are reused"]
#[doc = "and a line that occurs once is not kept."]
pub(crate) fn write_postings(
    connection: &Connection,
    lines: &mut HashMap<String, i64>,
    envelope: &JournalEnvelope,
    journal_key: i64,
) -> Result<(), ArtifactError> {
    let journal = envelope.journal();
    let mut name_line = connection
        .prepare_cached("INSERT OR IGNORE INTO posting_lines(line_id) VALUES(?1)")
        .map_err(|error| ArtifactError::adapter("preparing posting line write", error))?;
    let mut lookup = connection
        .prepare_cached("SELECT line_key FROM posting_lines WHERE line_id=?1")
        .map_err(|error| ArtifactError::adapter("preparing posting line read", error))?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO postings(journal_key,line_key,account_id,connection_id,asset_id,side,amount_mantissa,precision,role) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
    ).map_err(|error| ArtifactError::adapter("preparing journal posting write", error))?;
    for posting in journal.postings() {
        let line_key = line_key(
            connection,
            &mut name_line,
            &mut lookup,
            lines,
            posting.line_id().as_str(),
        )?;
        let account = *posting.account_id().into_uuid().as_bytes();
        let connection_id = *posting.connection_id().into_uuid().as_bytes();
        let asset = *posting.asset_id().into_uuid().as_bytes();
        insert
            .execute(params![
                journal_key,
                line_key,
                account.as_slice(),
                connection_id.as_slice(),
                asset.as_slice(),
                match posting.side() {
                    EntrySide::Debit => 0_i64,
                    EntrySide::Credit => 1_i64,
                },
                posting.amount().value().mantissa().to_be_bytes().as_slice(),
                i64::from(posting.amount().precision()),
                match posting.role() {
                    PostingRole::General => 0_i64,
                    PostingRole::Fee => 1_i64,
                },
            ])
            .map_err(|error| ArtifactError::adapter("writing journal posting", error))?;
    }
    Ok(())
}

fn line_key(
    connection: &Connection,
    name_line: &mut Statement<'_>,
    lookup: &mut Statement<'_>,
    lines: &mut HashMap<String, i64>,
    line_id: &str,
) -> Result<i64, ArtifactError> {
    if let Some(key) = lines.get(line_id) {
        return Ok(*key);
    }
    let inserted = name_line
        .execute([line_id])
        .map_err(|error| ArtifactError::adapter("writing posting line", error))?;
    let key = if inserted == 0 {
        lookup
            .query_row([line_id], |row| row.get(0))
            .map_err(|error| ArtifactError::adapter("reading posting line", error))?
    } else {
        connection.last_insert_rowid()
    };
    if inserted == 0 {
        lines.insert(line_id.to_owned(), key);
    }
    Ok(key)
}
