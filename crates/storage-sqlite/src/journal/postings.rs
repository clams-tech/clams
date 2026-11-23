#![doc = "Per-journal frame bounds and the posting rows of one stored journal."]

use std::collections::HashMap;

use clams_journal::JournalEnvelope;
use clams_journal::artifact::ArtifactError;
use clams_journal::frame::JournalFrameLimits;
use clams_ledger::{EntrySide, Instrument, PostingRole};
use rusqlite::{CachedStatement, Connection, Statement, params};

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
    instruments_cache: &mut HashMap<Instrument, i64>,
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
        "INSERT INTO postings(journal_key,line_key,account_id,instrument_key,asset_id,side,amount_mantissa,precision,role) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
    ).map_err(|error| ArtifactError::adapter("preparing journal posting write", error))?;
    let mut instruments = InstrumentKeys::new(connection, instruments_cache)?;
    for posting in journal.postings() {
        let line_key = line_key(
            connection,
            &mut name_line,
            &mut lookup,
            lines,
            posting.line_id().as_str(),
        )?;
        let account = *posting.account_id().into_uuid().as_bytes();
        let instrument_key = instruments.key(connection, posting.instrument())?;
        let asset = *posting.asset_id().into_uuid().as_bytes();
        insert
            .execute(params![
                journal_key,
                line_key,
                account.as_slice(),
                instrument_key,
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

#[doc = "Resolves instruments to their stable archive keys, reusing keys remembered across the build."]
struct InstrumentKeys<'conn, 'cache> {
    add: CachedStatement<'conn>,
    lookup: CachedStatement<'conn>,
    known: &'cache mut HashMap<Instrument, i64>,
}

impl<'conn, 'cache> InstrumentKeys<'conn, 'cache> {
    fn new(
        connection: &'conn Connection,
        known: &'cache mut HashMap<Instrument, i64>,
    ) -> Result<Self, ArtifactError> {
        let add = connection
            .prepare_cached(
                "INSERT OR IGNORE INTO instruments(connection_id,kind,provider_key) VALUES(?1,?2,?3)",
            )
            .map_err(|error| ArtifactError::adapter("preparing instrument write", error))?;
        let lookup = connection
            .prepare_cached(
                "SELECT instrument_key FROM instruments WHERE connection_id=?1 AND kind=?2 AND provider_key=?3",
            )
            .map_err(|error| ArtifactError::adapter("preparing instrument read", error))?;
        Ok(Self { add, lookup, known })
    }

    fn key(
        &mut self,
        connection: &Connection,
        instrument: Instrument,
    ) -> Result<i64, ArtifactError> {
        if let Some(key) = self.known.get(&instrument) {
            return Ok(*key);
        }
        let conn_bytes = *instrument.connection_id().into_uuid().as_bytes();
        let row = params![
            conn_bytes.as_slice(),
            i64::from(instrument.kind().code()),
            instrument.provider_key()
        ];
        let inserted = self
            .add
            .execute(row)
            .map_err(|error| ArtifactError::adapter("writing instrument", error))?;
        let key = if inserted == 0 {
            self.lookup
                .query_row(row, |row| row.get(0))
                .map_err(|error| ArtifactError::adapter("reading instrument key", error))?
        } else {
            connection.last_insert_rowid()
        };
        self.known.insert(instrument, key);
        Ok(key)
    }
}
