#![doc = "What the stored journals and issues attribute to each connection, read for per-source outcomes."]

use std::collections::{BTreeMap, HashMap};

use crate::api::StorageError;
use clams_ledger::ConnectionId;

use super::{UNIT_KIND_BITCOIN_TX, UNIT_KIND_STATEMENT_EVENT};
use crate::SqliteStorage;
use crate::codec::{decode_connection, map_sql_error};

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
    #[doc = "How many stored journals post to each distinct set of connections."]
    #[doc = ""]
    #[doc = "When every posting names one connection, which index seeks establish without reading"]
    #[doc = "postings, every journal belongs to that connection and the count is the journal table's"]
    #[doc = "row count. Otherwise one ordered scan of the postings groups them by journal."]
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
        let mut select = self
            .connection
            .prepare_cached("SELECT journal_key, connection_id FROM postings ORDER BY journal_key")
            .map_err(sql)?;
        let mut rows = select.query([]).map_err(sql)?;
        let mut counts = HashMap::<Vec<[u8; 16]>, u64>::new();
        let mut current = Vec::<[u8; 16]>::new();
        let mut open = None;
        while let Some(row) = rows.next().map_err(sql)? {
            let key: i64 = row.get(0).map_err(sql)?;
            let connection = connection_bytes(row.get_ref(1).map_err(sql)?)?;
            if open != Some(key) {
                tally(&mut counts, &mut current);
                open = Some(key);
            }
            current.push(connection);
        }
        tally(&mut counts, &mut current);
        for (connections, count) in counts {
            let connections = connections
                .iter()
                .map(|bytes| decode_connection(bytes))
                .collect::<Result<Vec<_>, _>>()?;
            sets.insert(connections, count);
        }
        Ok(sets)
    }

    fn posting_connections(&self) -> Result<Vec<Vec<u8>>, StorageError> {
        let sql = |error| map_sql_error("listing the connections the postings name", error);
        self.connection
            .prepare_cached(
                "WITH RECURSIVE ids(id) AS (SELECT MIN(connection_id) FROM postings UNION ALL SELECT (SELECT MIN(connection_id) FROM postings WHERE connection_id>ids.id) FROM ids WHERE ids.id IS NOT NULL) SELECT id FROM ids WHERE id IS NOT NULL",
            )
            .map_err(sql)?
            .query_map([], |row| row.get(0))
            .map_err(sql)?
            .collect::<Result<_, _>>()
            .map_err(sql)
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
    connections.sort_unstable();
    connections.dedup();
    if let Some(count) = counts.get_mut(connections.as_slice()) {
        *count = count.saturating_add(1);
    } else {
        counts.insert(connections.clone(), 1);
    }
    connections.clear();
}
