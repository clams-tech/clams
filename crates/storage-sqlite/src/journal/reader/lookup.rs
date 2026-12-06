#![doc = r" Batched lookup of journal envelopes by identity."]

use std::collections::HashMap;

use super::{
    ArtifactError, BTreeMap, BTreeSet, Connection, JournalEnvelope, JournalGroup, JournalId,
    Posting, SQLITE_VARIABLE_CHUNK, adapter, in_list_bucket, pad_in_list, params_from_iter,
    placeholders,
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

#[doc = r" Loads the postings for each requested journal storage key without re-reading the"]
#[doc = r" `journals` header table. Callers canonicalize posting order via [`JournalGroup::try_new`]."]
pub(crate) fn load_postings_by_keys(
    connection: &Connection,
    keys: &[i64],
) -> Result<HashMap<i64, Vec<Posting>>, ArtifactError> {
    let mut by_key: HashMap<i64, Vec<Posting>> = HashMap::with_capacity(keys.len());
    for chunk in keys.chunks(SQLITE_VARIABLE_CHUNK) {
        let bucket = in_list_bucket(chunk.len(), SQLITE_VARIABLE_CHUNK);
        let placeholders = placeholders(bucket);
        let sql = format!(
            "SELECT p.journal_key,l.line_id,p.account_id,i.connection_id,i.kind,i.provider_key,p.asset_id,p.side,p.amount_mantissa,p.precision,p.role FROM postings p CROSS JOIN instruments i ON i.instrument_key=p.instrument_key CROSS JOIN posting_lines l ON l.line_key=p.line_key WHERE p.journal_key IN ({placeholders})"
        );
        let mut statement = connection.prepare_cached(&sql).map_err(adapter)?;
        let mut rows = statement
            .query(params_from_iter(pad_in_list(chunk, bucket)))
            .map_err(adapter)?;
        while let Some(row) = rows.next().map_err(adapter)? {
            let key: i64 = row.get(0).map_err(adapter)?;
            by_key
                .entry(key)
                .or_insert_with(|| Vec::with_capacity(4))
                .push(super::decode_posting(row, 1)?);
        }
    }
    Ok(by_key)
}

pub(super) fn load_envelope_keys(
    connection: &Connection,
    keys: &[i64],
) -> Result<Vec<JournalEnvelope>, ArtifactError> {
    let mut pending: HashMap<i64, PendingEnvelope> = HashMap::with_capacity(keys.len());
    for chunk in keys.chunks(SQLITE_VARIABLE_CHUNK) {
        let bucket = in_list_bucket(chunk.len(), SQLITE_VARIABLE_CHUNK);
        let placeholders = placeholders(bucket);
        let sql = format!(
            "SELECT j.journal_key,j.journal_id,j.timestamp_seconds,j.timestamp_nanos,j.kind,j.canonical_entity_id,j.canonical_kind,j.memo,j.label,j.payment_hash,j.counterparty_address,l.line_id,p.account_id,i.connection_id,i.kind,i.provider_key,p.asset_id,p.side,p.amount_mantissa,p.precision,p.role FROM journals j CROSS JOIN postings p ON p.journal_key=j.journal_key CROSS JOIN instruments i ON i.instrument_key=p.instrument_key CROSS JOIN posting_lines l ON l.line_key=p.line_key WHERE j.journal_key IN ({placeholders})"
        );
        let mut statement = connection.prepare_cached(&sql).map_err(adapter)?;
        let mut rows = statement
            .query(params_from_iter(pad_in_list(chunk, bucket)))
            .map_err(adapter)?;
        while let Some(row) = rows.next().map_err(adapter)? {
            let key: i64 = row.get(0).map_err(adapter)?;
            let posting = super::decode_posting(row, 11)?;
            match pending.entry(key) {
                std::collections::hash_map::Entry::Occupied(mut entry) => {
                    entry.get_mut().postings.push(posting);
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let mut envelope = PendingEnvelope::from_row(row)?;
                    envelope.postings.push(posting);
                    entry.insert(envelope);
                }
            }
        }
    }
    keys.iter()
        .map(|key| {
            pending
                .remove(key)
                .ok_or(ArtifactError::InvalidData("selected journal disappeared"))?
                .finish()
        })
        .collect()
}

struct PendingEnvelope {
    id: JournalId,
    timestamp: clams_ledger::Timestamp,
    kind: clams_journal::JournalKind,
    origin: clams_journal::JournalOrigin,
    details: clams_journal::JournalSourceDetails,
    postings: Vec<clams_ledger::Posting>,
}

impl PendingEnvelope {
    fn from_row(row: &rusqlite::Row<'_>) -> Result<Self, ArtifactError> {
        Ok(Self {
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
            details: clams_journal::JournalSourceDetails {
                memo: row.get(7).map_err(adapter)?,
                label: row.get(8).map_err(adapter)?,
                payment_hash: row.get(9).map_err(adapter)?,
                counterparty_address: row.get(10).map_err(adapter)?,
            },
            postings: Vec::new(),
        })
    }

    fn finish(self) -> Result<JournalEnvelope, ArtifactError> {
        let journal = JournalGroup::try_new(self.id, self.timestamp, self.postings)?;
        Ok(JournalEnvelope::new(journal, self.kind, self.origin).with_details(self.details))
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
        let bucket = in_list_bucket(chunk.len(), SQLITE_VARIABLE_CHUNK);
        let placeholders = placeholders(bucket);
        let mut statement = connection
            .prepare_cached(&format!(
                "SELECT journal_key,journal_id FROM journals WHERE journal_id IN ({placeholders})"
            ))
            .map_err(adapter)?;
        let pairs = statement
            .query_map(params_from_iter(pad_in_list(chunk, bucket)), |row| {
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
