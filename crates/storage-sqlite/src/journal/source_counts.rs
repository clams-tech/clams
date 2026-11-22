#![doc = "What the stored journals and issues attribute to each connection, read for per-source outcomes."]

use std::collections::{BTreeMap, HashMap};

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{Connection, params, params_from_iter};

use super::{UNIT_KIND_BITCOIN_TX, UNIT_KIND_STATEMENT_EVENT};
use crate::SqliteStorage;
use crate::codec::{SQLITE_VARIABLE_CHUNK, placeholders};
use crate::codec::{decode_connection, map_sql_error};
use crate::journal_members::POSTED_CONNECTIONS;

#[doc = "The stored issues, counted by what raised them."]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct IssueCounts {
    #[doc = "Issues owned by a connection, by `(connection, unit kind, issue code)`."]
    pub owned: BTreeMap<(ConnectionId, i64, i64), u64>,
    #[doc = "On-chain issues no connection owns, by the network their unit key names."]
    pub unowned_onchain: BTreeMap<String, u64>,
    #[doc = "Issues of statement events, which no connection owns."]
    pub statement_events: u64,
    #[doc = "Issues of every kind."]
    pub total: u64,
}

impl SqliteStorage {
    #[doc = "How many stored journals post to each distinct list of connections, in departure order."]
    #[doc = ""]
    #[doc = "A journal's connections are listed once each: first those its credit postings name, where"]
    #[doc = "value leaves, then those only its debit postings name. Within a side, postings sort by"]
    #[doc = "precision, then larger stored amounts first, then posting line id. The order follows the"]
    #[doc = "source data, so the first listed connection is the same in every book built from it."]
    #[doc = ""]
    #[doc = "When every posting names one connection, which index seeks"]
    #[doc = "establish without reading postings, every journal belongs to that connection and the count is"]
    #[doc = "the journal table's row count. Otherwise one scan of the postings in journal order groups them"]
    #[doc = "by journal, and only the journals naming several connections are read again, in batches, to"]
    #[doc = "order their connections."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn journals_by_connections(
        &self,
    ) -> Result<BTreeMap<Vec<ConnectionId>, u64>, StorageError> {
        let sql = |error| map_sql_error("counting the stored journals by connection", error);
        let connections = self.posting_connections()?;
        let mut sets = BTreeMap::new();
        if let [only] = connections.as_slice() {
            let journals: u64 = self
                .connection
                .query_row("SELECT COUNT(*) FROM journals", [], |row| row.get(0))
                .map_err(sql)?;
            if journals != 0 {
                sets.insert(vec![decode_connection(only)?], journals);
            }
            return Ok(sets);
        }
        let instruments = self.instrument_connections()?;
        let mut select = self
            .connection
            .prepare_cached("SELECT journal_key, instrument_key FROM postings ORDER BY journal_key")
            .map_err(sql)?;
        let mut rows = select.query([]).map_err(sql)?;
        let mut counts = HashMap::<Vec<[u8; 16]>, u64>::new();
        let mut journal = Journal::default();
        let mut shared = Vec::new();
        while let Some(row) = rows.next().map_err(sql)? {
            let key: i64 = row.get(0).map_err(sql)?;
            let instrument: i64 = row.get(1).map_err(sql)?;
            let connection = *instruments.get(&instrument).ok_or_else(|| {
                StorageError::Corruption(format!("posting instrument {instrument} is not stored"))
            })?;
            if journal.key != Some(key) {
                journal.settle(&self.connection, &mut counts, &mut shared)?;
                journal.key = Some(key);
            }
            if !journal.connections.contains(&connection) {
                journal.connections.push(connection);
            }
        }
        journal.settle(&self.connection, &mut counts, &mut shared)?;
        count_departures(&self.connection, &mut counts, &shared)?;
        decoded_counts(counts)
    }

    fn instrument_connections(&self) -> Result<HashMap<i64, [u8; 16]>, StorageError> {
        let sql = |error| map_sql_error("reading the connection of each instrument", error);
        let mut select = self
            .connection
            .prepare_cached("SELECT instrument_key, connection_id FROM instruments")
            .map_err(sql)?;
        let mut rows = select.query([]).map_err(sql)?;
        let mut connections = HashMap::new();
        while let Some(row) = rows.next().map_err(sql)? {
            let connection = connection_bytes(row.get_ref(1).map_err(sql)?)?;
            connections.insert(row.get(0).map_err(sql)?, connection);
        }
        Ok(connections)
    }

    fn posting_connections(&self) -> Result<Vec<Vec<u8>>, StorageError> {
        let sql = |error| map_sql_error("listing the connections the postings name", error);
        self.connection
            .prepare_cached(&format!(
                "WITH {POSTED_CONNECTIONS} SELECT id FROM ids ORDER BY id"
            ))
            .map_err(sql)?
            .query_map([], |row| row.get(0))
            .map_err(sql)?
            .collect::<Result<_, _>>()
            .map_err(sql)
    }

    #[doc = "Counts statement journals by their posting connections in the same departure order as all journals."]
    #[doc = "# Errors"]
    #[doc = "Returns database and malformed connection errors."]
    pub fn statement_journals_by_connections(
        &self,
    ) -> Result<BTreeMap<Vec<ConnectionId>, u64>, StorageError> {
        let mut counts = HashMap::new();
        ordered_counts(
            &self.connection,
            &mut counts,
            "SELECT journal_key FROM journals WHERE unit_kind=?",
            params![UNIT_KIND_STATEMENT_EVENT],
        )?;
        decoded_counts(counts)
    }

    #[doc = "How many current statement events the root holds."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn statement_event_count(&self) -> Result<u64, StorageError> {
        self.connection
            .query_row("SELECT COUNT(*) FROM statement_heads", [], |row| row.get(0))
            .map_err(|error| map_sql_error("counting the statement events", error))
    }

    #[doc = "Counts the stored issues by owner, unit kind and code."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn issue_counts(&self) -> Result<IssueCounts, StorageError> {
        let sql = |error| map_sql_error("counting the stored issues by connection", error);
        let mut counts = IssueCounts::default();
        let mut select = self
            .connection
            .prepare_cached(
                "SELECT connection_id, unit_kind, code, unit_key FROM issues ORDER BY issue_key",
            )
            .map_err(sql)?;
        let mut rows = select.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            counts.total = counts.total.saturating_add(1);
            let owner: Option<Vec<u8>> = row.get(0).map_err(sql)?;
            let kind: i64 = row.get(1).map_err(sql)?;
            if let Some(owner) = owner {
                let code: i64 = row.get(2).map_err(sql)?;
                let slot = counts
                    .owned
                    .entry((decode_connection(&owner)?, kind, code))
                    .or_default();
                *slot = slot.saturating_add(1);
            } else if kind == UNIT_KIND_STATEMENT_EVENT {
                counts.statement_events = counts.statement_events.saturating_add(1);
            } else if kind == UNIT_KIND_BITCOIN_TX {
                let key: Vec<u8> = row.get(3).map_err(sql)?;
                let network = String::from_utf8_lossy(&key)
                    .split_once(':')
                    .map_or_else(String::new, |(network, _)| network.to_owned());
                let slot = counts.unowned_onchain.entry(network).or_default();
                *slot = slot.saturating_add(1);
            }
        }
        Ok(counts)
    }
}

#[doc = "The postings of one journal read so far: its key and each connection they name, once."]
#[derive(Default)]
struct Journal {
    key: Option<i64>,
    connections: Vec<[u8; 16]>,
}

impl Journal {
    #[doc = "Counts a journal that names one connection. A journal naming several is kept in `shared`"]
    #[doc = "until a batch of them is full, then counted in departure order."]
    fn settle(
        &mut self,
        connection: &Connection,
        counts: &mut HashMap<Vec<[u8; 16]>, u64>,
        shared: &mut Vec<i64>,
    ) -> Result<(), StorageError> {
        match (self.key, self.connections.len()) {
            (Some(key), 2..) => {
                shared.push(key);
                if shared.len() == SQLITE_VARIABLE_CHUNK {
                    count_departures(connection, counts, shared)?;
                    shared.clear();
                }
                self.connections.clear();
            }
            _ => tally(counts, &mut self.connections),
        }
        Ok(())
    }
}

#[doc = "Counts the journals `keys`, each naming several connections, by their connections in departure"]
#[doc = "order."]
fn count_departures(
    connection: &Connection,
    counts: &mut HashMap<Vec<[u8; 16]>, u64>,
    keys: &[i64],
) -> Result<(), StorageError> {
    if keys.is_empty() {
        return Ok(());
    }
    ordered_counts(
        connection,
        counts,
        &placeholders(keys.len()),
        params_from_iter(keys),
    )
}

fn ordered_counts(
    connection: &Connection,
    counts: &mut HashMap<Vec<[u8; 16]>, u64>,
    selection: &str,
    parameters: impl rusqlite::Params,
) -> Result<(), StorageError> {
    let sql = |error| map_sql_error("ordering the connections of shared journals", error);
    let mut select = connection
        .prepare_cached(&format!(
            "SELECT p.journal_key, i.connection_id FROM postings p CROSS JOIN instruments i ON i.instrument_key=p.instrument_key CROSS JOIN posting_lines l ON l.line_key=p.line_key WHERE p.journal_key IN ({selection}) ORDER BY p.journal_key, p.side DESC, p.precision, p.amount_mantissa DESC, l.line_id"
        ))
        .map_err(sql)?;
    let mut rows = select.query(parameters).map_err(sql)?;
    let mut current = Vec::<[u8; 16]>::new();
    let mut open = None;
    while let Some(row) = rows.next().map_err(sql)? {
        let key: i64 = row.get(0).map_err(sql)?;
        let connection = connection_bytes(row.get_ref(1).map_err(sql)?)?;
        if open != Some(key) {
            tally(counts, &mut current);
            open = Some(key);
        }
        current.push(connection);
    }
    tally(counts, &mut current);
    Ok(())
}

fn connection_bytes(value: rusqlite::types::ValueRef<'_>) -> Result<[u8; 16], StorageError> {
    let bytes = value.as_blob().map_err(|error| {
        StorageError::Corruption(format!("posting connection is not a blob: {error}"))
    })?;
    <[u8; 16]>::try_from(bytes).map_err(|error| {
        StorageError::Corruption(format!("posting connection must be 16 bytes: {error}"))
    })
}

fn tally(counts: &mut HashMap<Vec<[u8; 16]>, u64>, connections: &mut Vec<[u8; 16]>) {
    if connections.is_empty() {
        return;
    }
    let mut seen = Vec::with_capacity(connections.len());
    connections.retain(|connection| {
        let first = !seen.contains(connection);
        if first {
            seen.push(*connection);
        }
        first
    });
    if let Some(count) = counts.get_mut(connections.as_slice()) {
        *count = count.saturating_add(1);
    } else {
        counts.insert(connections.clone(), 1);
    }
    connections.clear();
}

fn decoded_counts(
    counts: HashMap<Vec<[u8; 16]>, u64>,
) -> Result<BTreeMap<Vec<ConnectionId>, u64>, StorageError> {
    let mut sets = BTreeMap::new();
    for (connections, count) in counts {
        let connections = connections
            .iter()
            .map(|bytes| decode_connection(bytes))
            .collect::<Result<Vec<_>, _>>()?;
        sets.insert(connections, count);
    }
    Ok(sets)
}
