#![doc = r" Batched lookup of journal envelopes by identity."]

use super::{
    ArtifactError, BTreeMap, BTreeSet, Connection, JournalEnvelope, JournalGroup, JournalId,
    SQLITE_VARIABLE_CHUNK, adapter, params_from_iter,
};

#[doc = r" Loads a selected set with immutable kind and origin from the current journals, preserving"]
#[doc = r" request order, duplicates, and misses."]
pub(crate) fn get_many_envelopes(
    connection: &Connection,
    ids: &[JournalId],
) -> Result<Vec<Option<JournalEnvelope>>, ArtifactError> {
    let selected = select_journals(connection, ids)?;
    let keys = selected.values().copied().collect::<Vec<_>>();
    let journals = load_envelope_keys(connection, &keys)?;
    let by_id = selected
        .into_keys()
        .zip(journals)
        .collect::<BTreeMap<_, _>>();
    Ok(ids
        .iter()
        .map(|id| by_id.get(id.as_str()).cloned())
        .collect())
}

pub(super) fn load_envelope_keys(
    connection: &Connection,
    keys: &[i64],
) -> Result<Vec<JournalEnvelope>, ArtifactError> {
    let mut by_key = BTreeMap::new();
    for chunk in keys.chunks(SQLITE_VARIABLE_CHUNK) {
        let placeholders = (1..=chunk.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT j.journal_key,j.journal_id,j.timestamp_seconds,j.timestamp_nanos,j.kind,j.canonical_entity_id,j.canonical_kind,l.line_id,p.account_id,i.connection_id,i.kind,i.provider_key,p.asset_id,p.side,p.amount_mantissa,p.precision,p.role FROM journals j JOIN postings p ON p.journal_key=j.journal_key JOIN instruments i ON i.instrument_key=p.instrument_key JOIN posting_lines l ON l.line_key=p.line_key WHERE j.journal_key IN ({placeholders}) ORDER BY j.journal_key,l.line_id"
        );
        let mut statement = connection.prepare(&sql).map_err(adapter)?;
        let mut rows = statement
            .query(params_from_iter(chunk.iter()))
            .map_err(adapter)?;
        let mut current: Option<PendingEnvelope> = None;
        while let Some(row) = rows.next().map_err(adapter)? {
            let key: i64 = row.get(0).map_err(adapter)?;
            if current.as_ref().is_some_and(|pending| pending.key != key) {
                let completed = current
                    .take()
                    .ok_or(ArtifactError::InvalidData("missing journal accumulator"))?;
                by_key.insert(completed.key, completed.finish()?);
            }
            if current.is_none() {
                current = Some(PendingEnvelope::from_row(row)?);
            }
            current
                .as_mut()
                .ok_or(ArtifactError::InvalidData("missing journal accumulator"))?
                .postings
                .push(super::decode_posting(row, 7)?);
        }
        if let Some(completed) = current {
            by_key.insert(completed.key, completed.finish()?);
        }
    }
    keys.iter()
        .map(|key| {
            by_key
                .remove(key)
                .ok_or(ArtifactError::InvalidData("selected journal disappeared"))
        })
        .collect()
}

struct PendingEnvelope {
    key: i64,
    id: JournalId,
    timestamp: clams_ledger::DateTime<clams_ledger::Utc>,
    kind: clams_journal::JournalKind,
    origin: clams_journal::JournalOrigin,
    postings: Vec<clams_ledger::Posting>,
}

impl PendingEnvelope {
    fn from_row(row: &rusqlite::Row<'_>) -> Result<Self, ArtifactError> {
        Ok(Self {
            key: row.get(0).map_err(adapter)?,
            id: JournalId::new(&row.get::<_, String>(1).map_err(adapter)?)?,
            timestamp: super::decode_timestamp(
                row.get(2).map_err(adapter)?,
                row.get(3).map_err(adapter)?,
            )?,
            kind: super::decode_kind(row.get(4).map_err(adapter)?)?,
            origin: super::decode_origin(
                row.get(5).map_err(adapter)?,
                row.get(6).map_err(adapter)?,
            )?,
            postings: Vec::new(),
        })
    }

    fn finish(self) -> Result<JournalEnvelope, ArtifactError> {
        let journal = JournalGroup::try_new(self.id, self.timestamp, self.postings)?;
        Ok(JournalEnvelope::new(journal, self.kind, self.origin))
    }
}

#[doc = "Reads the storage key of each distinct requested journal ID, querying"]
#[doc = "in SQLite-variable-sized chunks."]
fn select_journals(
    connection: &Connection,
    ids: &[JournalId],
) -> Result<BTreeMap<String, i64>, ArtifactError> {
    let unique: BTreeSet<_> = ids.iter().map(JournalId::as_str).collect();
    let mut selected = BTreeMap::new();
    let values = unique.into_iter().collect::<Vec<_>>();
    for chunk in values.chunks(SQLITE_VARIABLE_CHUNK) {
        let placeholders = (1..=chunk.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut statement = connection
            .prepare(&format!(
                "SELECT journal_key,journal_id FROM journals WHERE journal_id IN ({placeholders})"
            ))
            .map_err(adapter)?;
        let pairs = statement
            .query_map(params_from_iter(chunk.iter()), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(adapter)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(adapter)?;
        for (key, id) in pairs {
            selected.insert(id, key);
        }
    }
    Ok(selected)
}
