#![doc = "Indexed lookup of retained on-chain Bitcoin and Liquid event IDs by transaction ID."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::ConnectionId;
use clams_source::EventId;
use rusqlite::{Connection, Rows, params, params_from_iter, types::Value};

use crate::{
    SqliteReadView, UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIQUID_TRANSACTION,
    api::StorageError,
    codec::{SQLITE_VARIABLE_CHUNK, connection_blob, decode_connection, map_sql_error},
};

const JOURNALS_BY_TXID_SQL: &str = "SELECT DISTINCT canonical_entity_id \
    FROM journals \
    WHERE unit_kind IN (?1, ?2) AND unit_key = ?3";

const JOURNALS_BY_TXID_CONNECTION_SQL: &str = "SELECT DISTINCT j.canonical_entity_id \
    FROM journals j \
    WHERE j.unit_kind IN (?1, ?2) \
      AND j.unit_key = ?3 \
      AND EXISTS( \
          SELECT 1 \
          FROM postings p \
          JOIN instruments i ON i.instrument_key = p.instrument_key \
          WHERE p.journal_key = j.journal_key \
            AND i.connection_id = ?4 \
      )";

const ISSUES_ONCHAIN_SQL: &str = "SELECT DISTINCT event_id \
    FROM issues \
    WHERE unit_kind IN (?1, ?2) \
      AND event_id IS NOT NULL \
      AND (substr(event_id, 1, 3) = 'tx:' OR substr(event_id, 1, 7) = 'liquid:')";

const ISSUES_ONCHAIN_CONNECTION_SQL: &str = "SELECT DISTINCT event_id \
    FROM issues \
    WHERE unit_kind IN (?1, ?2) \
      AND event_id IS NOT NULL \
      AND (substr(event_id, 1, 3) = 'tx:' OR substr(event_id, 1, 7) = 'liquid:') \
      AND connection_id = ?3";

#[doc = "Extracts the 64-character lowercase hex txid from a Bitcoin (`tx:<network>:<txid>`) or Liquid (`liquid:<genesis>:<txid>`) event ID."]
#[must_use]
pub fn extract_onchain_txid(event_id: &EventId) -> Option<&str> {
    extract_onchain_txid_str(event_id.as_str())
}

impl SqliteReadView {
    #[doc = "Returns the sorted deduplicated retained event IDs for an on-chain Bitcoin or Liquid transaction ID, optionally filtered to one connection."]
    #[doc = ""]
    #[doc = "Uses the `journals_by_unit` index for published journals and checks review-held on-chain issues."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite read errors."]
    pub fn onchain_txid_event_ids(
        &self,
        txid_hex: &str,
        connection: Option<ConnectionId>,
    ) -> Result<Vec<EventId>, StorageError> {
        if !is_hex_txid(txid_hex) {
            return Ok(Vec::new());
        }
        let normalized = txid_hex.to_ascii_lowercase();
        let mut results =
            self.onchain_txid_event_ids_batch(std::slice::from_ref(&normalized), connection)?;
        Ok(results.remove(&normalized).unwrap_or_default())
    }

    #[doc = "Returns sorted deduplicated retained event IDs keyed by normalized lowercase 64-hex transaction ID, optionally filtered to one connection."]
    #[doc = ""]
    #[doc = "Uses the `journals_by_unit` index for published journals and scans review-held on-chain issues at most once across the batch. Unmatched or malformed transaction IDs are omitted from the returned map."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite read errors."]
    pub fn onchain_txid_event_ids_batch(
        &self,
        txids: &[String],
        connection: Option<ConnectionId>,
    ) -> Result<BTreeMap<String, Vec<EventId>>, StorageError> {
        let requested: BTreeSet<String> = txids
            .iter()
            .filter(|txid| is_hex_txid(txid))
            .map(|txid| txid.to_ascii_lowercase())
            .collect();
        if requested.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut found: BTreeMap<String, BTreeSet<EventId>> = BTreeMap::new();
        collect_journal_events_batch(&self.connection, &requested, connection, &mut found)?;
        collect_issue_events_batch(&self.connection, &requested, connection, &mut found)?;
        Ok(found
            .into_iter()
            .map(|(txid, events)| (txid, events.into_iter().collect()))
            .collect())
    }

    #[doc = "Returns sorted deduplicated connection IDs referenced by journals or review issues for each requested event ID."]
    #[doc = ""]
    #[doc = "Events with no matching published journal or issue connection are omitted from the returned map."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns stored-identity or SQLite read errors."]
    pub fn event_connection_ids_batch(
        &self,
        event_ids: &[EventId],
    ) -> Result<BTreeMap<EventId, Vec<ConnectionId>>, StorageError> {
        let unique: Vec<&EventId> = event_ids
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if unique.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut found: BTreeMap<EventId, BTreeSet<ConnectionId>> = BTreeMap::new();
        for chunk in unique.chunks(SQLITE_VARIABLE_CHUNK) {
            let placeholders = (1..=chunk.len())
                .map(|index| format!("?{index}"))
                .collect::<Vec<_>>()
                .join(",");
            let values: Vec<Value> = chunk
                .iter()
                .map(|id| Value::Text(id.as_str().to_owned()))
                .collect();
            let journal_sql = format!(
                "SELECT DISTINCT j.canonical_entity_id, i.connection_id \
                 FROM journals j \
                 JOIN postings p ON p.journal_key = j.journal_key \
                 JOIN instruments i ON i.instrument_key = p.instrument_key \
                 WHERE j.canonical_entity_id IN ({placeholders})"
            );
            collect_event_connections(
                &self.connection,
                &journal_sql,
                &values,
                "querying journal event connections",
                &mut found,
            )?;
            let issue_sql = format!(
                "SELECT DISTINCT event_id, connection_id \
                 FROM issues \
                 WHERE event_id IN ({placeholders}) \
                   AND connection_id IS NOT NULL"
            );
            collect_event_connections(
                &self.connection,
                &issue_sql,
                &values,
                "querying issue event connections",
                &mut found,
            )?;
        }
        Ok(found
            .into_iter()
            .map(|(event_id, connections)| (event_id, connections.into_iter().collect()))
            .collect())
    }
}

fn is_hex_txid(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_lower_hex_64(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn extract_onchain_txid_str(text: &str) -> Option<&str> {
    if let Some(rest) = text.strip_prefix("tx:") {
        let (network, txid) = rest.split_once(':')?;
        return (!network.is_empty() && is_lower_hex_64(txid)).then_some(txid);
    }
    if let Some(rest) = text.strip_prefix("liquid:") {
        let (genesis, txid) = rest.split_once(':')?;
        return (is_lower_hex_64(genesis) && is_lower_hex_64(txid)).then_some(txid);
    }
    None
}

fn collect_journal_events_batch(
    db: &Connection,
    txids: &BTreeSet<String>,
    connection: Option<ConnectionId>,
    found: &mut BTreeMap<String, BTreeSet<EventId>>,
) -> Result<(), StorageError> {
    if let Some(connection_id) = connection {
        let blob = connection_blob(connection_id);
        let mut statement = db
            .prepare_cached(JOURNALS_BY_TXID_CONNECTION_SQL)
            .map_err(|error| map_sql_error("preparing on-chain txid journal lookup", error))?;
        for txid in txids {
            let rows = statement
                .query(params![
                    UNIT_KIND_BITCOIN_TX,
                    UNIT_KIND_LIQUID_TRANSACTION,
                    txid.as_bytes(),
                    blob.as_slice(),
                ])
                .map_err(|error| map_sql_error("querying on-chain txid journals", error))?;
            collect_event_ids_for_txid(rows, txid, found)?;
        }
        return Ok(());
    }
    let mut statement = db
        .prepare_cached(JOURNALS_BY_TXID_SQL)
        .map_err(|error| map_sql_error("preparing on-chain txid journal lookup", error))?;
    for txid in txids {
        let rows = statement
            .query(params![
                UNIT_KIND_BITCOIN_TX,
                UNIT_KIND_LIQUID_TRANSACTION,
                txid.as_bytes(),
            ])
            .map_err(|error| map_sql_error("querying on-chain txid journals", error))?;
        collect_event_ids_for_txid(rows, txid, found)?;
    }
    Ok(())
}

fn collect_issue_events_batch(
    db: &Connection,
    txids: &BTreeSet<String>,
    connection: Option<ConnectionId>,
    found: &mut BTreeMap<String, BTreeSet<EventId>>,
) -> Result<(), StorageError> {
    let requested: BTreeSet<&str> = txids.iter().map(String::as_str).collect();
    if let Some(connection_id) = connection {
        let blob = connection_blob(connection_id);
        let mut statement = db
            .prepare_cached(ISSUES_ONCHAIN_CONNECTION_SQL)
            .map_err(|error| map_sql_error("preparing on-chain txid issue lookup", error))?;
        let rows = statement
            .query(params![
                UNIT_KIND_BITCOIN_TX,
                UNIT_KIND_LIQUID_TRANSACTION,
                blob.as_slice(),
            ])
            .map_err(|error| map_sql_error("querying on-chain txid issues", error))?;
        return collect_matching_issue_events(rows, &requested, found);
    }
    let mut statement = db
        .prepare_cached(ISSUES_ONCHAIN_SQL)
        .map_err(|error| map_sql_error("preparing on-chain txid issue lookup", error))?;
    let rows = statement
        .query(params![UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIQUID_TRANSACTION])
        .map_err(|error| map_sql_error("querying on-chain txid issues", error))?;
    collect_matching_issue_events(rows, &requested, found)
}

fn collect_event_ids_for_txid(
    mut rows: Rows<'_>,
    txid: &str,
    found: &mut BTreeMap<String, BTreeSet<EventId>>,
) -> Result<(), StorageError> {
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading on-chain txid event identity", error))?
    {
        let text: String = row
            .get(0)
            .map_err(|error| map_sql_error("decoding on-chain txid event identity", error))?;
        let id = EventId::new(&text).map_err(StorageError::corrupt_because(
            "invalid on-chain event identity",
        ))?;
        found.entry(txid.to_owned()).or_default().insert(id);
    }
    Ok(())
}

fn collect_matching_issue_events(
    mut rows: Rows<'_>,
    requested: &BTreeSet<&str>,
    found: &mut BTreeMap<String, BTreeSet<EventId>>,
) -> Result<(), StorageError> {
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading on-chain txid issue identity", error))?
    {
        let text: String = row
            .get(0)
            .map_err(|error| map_sql_error("decoding on-chain txid issue identity", error))?;
        let Some(txid) = extract_onchain_txid_str(&text) else {
            continue;
        };
        if !requested.contains(txid) {
            continue;
        }
        let txid = txid.to_owned();
        let id = EventId::new(&text).map_err(StorageError::corrupt_because(
            "invalid on-chain event identity",
        ))?;
        found.entry(txid).or_default().insert(id);
    }
    Ok(())
}

fn collect_event_connections(
    db: &Connection,
    sql: &str,
    values: &[Value],
    operation: &'static str,
    found: &mut BTreeMap<EventId, BTreeSet<ConnectionId>>,
) -> Result<(), StorageError> {
    let mut statement = db
        .prepare(sql)
        .map_err(|error| map_sql_error(operation, error))?;
    let mut rows = statement
        .query(params_from_iter(values.iter().cloned()))
        .map_err(|error| map_sql_error(operation, error))?;
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error(operation, error))?
    {
        let text: String = row
            .get(0)
            .map_err(|error| map_sql_error(operation, error))?;
        let raw_connection: Vec<u8> = row
            .get(1)
            .map_err(|error| map_sql_error(operation, error))?;
        let event_id = EventId::new(&text).map_err(StorageError::corrupt_because(
            "invalid event identity in connection lookup",
        ))?;
        let connection_id = decode_connection(&raw_connection)?;
        found.entry(event_id).or_default().insert(connection_id);
    }
    Ok(())
}

