#![doc = "Reads and applies native txid-based statement-to-onchain transfer correlations over stored journals."]

mod candidates;

use std::collections::BTreeSet;

use clams_journal::artifact::DirtyUnits;
use clams_journal::decisions::{TxidTransferMatch, match_txid_transfers, parse_txid_link_key};
use rusqlite::{Connection, params};

use crate::api::StorageError;
use crate::codec::{SQLITE_VARIABLE_CHUNK, account_blob, map_sql_error, placeholders};
use crate::{SqliteReadView, SqliteStorage, UNIT_KIND_BITCOIN_TX, UNIT_KIND_STATEMENT_EVENT};

use candidates::{
    CandidateMode, clearing_account, load_chart, load_onchain_candidates, load_statement_candidates,
};

fn sql(error: rusqlite::Error) -> StorageError {
    map_sql_error("correlating txid transfers", error)
}

impl SqliteStorage {
    #[doc = "Returns distinct `journals.link_key` values currently stored on the named statement event units."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn statement_link_keys(
        &self,
        statement_ids: &[&str],
    ) -> Result<Vec<Vec<u8>>, StorageError> {
        let mut keys = BTreeSet::new();
        for chunk in statement_ids.chunks(SQLITE_VARIABLE_CHUNK) {
            let mut statement = self
                .connection
                .prepare_cached(&format!(
                    "SELECT DISTINCT link_key FROM journals WHERE unit_kind=?1 AND link_key IS NOT NULL AND CAST(unit_key AS TEXT) IN ({})",
                    placeholders(chunk.len())
                ))
                .map_err(sql)?;
            let mut values = Vec::with_capacity(chunk.len().saturating_add(1));
            values.push(rusqlite::types::Value::Integer(UNIT_KIND_STATEMENT_EVENT));
            values.extend(
                chunk
                    .iter()
                    .map(|id| rusqlite::types::Value::Text((*id).to_owned())),
            );
            let rows = statement
                .query_map(rusqlite::params_from_iter(values), |row| {
                    row.get::<_, Vec<u8>>(0)
                })
                .map_err(sql)?;
            for key in rows {
                keys.insert(key.map_err(sql)?);
            }
        }
        Ok(keys.into_iter().collect())
    }

    #[doc = "Returns statement event units whose stored `link_key` names any txid in `txids` or any network in `networks`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn statement_units_for_txid_links(
        &self,
        txids: &BTreeSet<String>,
        networks: &BTreeSet<String>,
    ) -> Result<Vec<(i64, Vec<u8>)>, StorageError> {
        if txids.is_empty() && networks.is_empty() {
            return Ok(Vec::new());
        }
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT unit_key, link_key FROM journals WHERE unit_kind=?1 AND link_key IS NOT NULL",
            )
            .map_err(sql)?;
        let mut rows = statement.query([UNIT_KIND_STATEMENT_EVENT]).map_err(sql)?;
        let mut units = Vec::new();
        while let Some(row) = rows.next().map_err(sql)? {
            let unit_key: Vec<u8> = row.get(0).map_err(sql)?;
            let link_key: Vec<u8> = row.get(1).map_err(sql)?;
            if let Some((network, txid)) = parse_txid_link_key(&link_key)
                && (txids.contains(txid) || networks.contains(network))
            {
                units.push((UNIT_KIND_STATEMENT_EVENT, unit_key));
            }
        }
        Ok(units)
    }

    #[doc = "Reclassifies uniquely matched `(network, txid)` statement and on-chain counterlegs to"]
    #[doc = "`InternalTransferClearing` inside the active process transaction."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database or chart corruption errors."]
    pub fn correlate_txid_transfers(&self, dirty: Option<&DirtyUnits>) -> Result<(), StorageError> {
        let keys = touched_link_keys(&self.connection, dirty)?;
        if keys.is_empty() {
            return Ok(());
        }
        let Some(clearing) = clearing_account(&self.connection)? else {
            return Ok(());
        };
        let (chart, owned) = load_chart(&self.connection)?;
        let clearing_bytes = account_blob(clearing);
        let mut update = self
            .connection
            .prepare_cached(
                "UPDATE postings SET account_id=?1 WHERE journal_key=(SELECT journal_key FROM journals WHERE journal_id=?2) AND line_key=(SELECT line_key FROM posting_lines WHERE line_id=?3)",
            )
            .map_err(sql)?;
        for link_key in keys {
            let Some((network, txid)) = parse_txid_link_key(&link_key) else {
                continue;
            };
            let statements = load_statement_candidates(
                &self.connection,
                &chart,
                &owned,
                &link_key,
                CandidateMode::RawUnlinked,
            )?;
            if statements.is_empty() {
                continue;
            }
            let onchain = load_onchain_candidates(
                &self.connection,
                &chart,
                &owned,
                network,
                txid,
                CandidateMode::RawUnlinked,
            )?;
            for matched in match_txid_transfers(&statements, &onchain, clearing) {
                for line in [&matched.departure, &matched.arrival] {
                    update
                        .execute(params![
                            clearing_bytes.as_slice(),
                            line.journal_id.as_str(),
                            line.line_id.as_str(),
                        ])
                        .map_err(sql)?;
                }
            }
        }
        Ok(())
    }
}

impl SqliteReadView {
    #[doc = "Returns active native txid-linked statement-to-onchain transfers for `network`, respecting"]
    #[doc = "event exclusions and account overrides in this repeatable read snapshot."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database or chart corruption errors."]
    pub fn txid_transfer_matches(
        &self,
        network: &str,
    ) -> Result<Vec<TxidTransferMatch>, StorageError> {
        let prefix = format!("txid:{network}:");
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT DISTINCT link_key FROM journals WHERE unit_kind=?1 AND link_key IS NOT NULL",
            )
            .map_err(sql)?;
        let mut rows = statement.query([UNIT_KIND_STATEMENT_EVENT]).map_err(sql)?;
        let mut keys = Vec::new();
        while let Some(row) = rows.next().map_err(sql)? {
            let key: Vec<u8> = row.get(0).map_err(sql)?;
            if key.starts_with(prefix.as_bytes()) {
                keys.push(key);
            }
        }
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let Some(clearing) = clearing_account(&self.connection)? else {
            return Ok(Vec::new());
        };
        let (chart, owned) = load_chart(&self.connection)?;
        let mode = CandidateMode::EffectiveClearing(clearing);
        let mut matches = Vec::new();
        for link_key in keys {
            let Some((_, txid)) = parse_txid_link_key(&link_key) else {
                continue;
            };
            let statements =
                load_statement_candidates(&self.connection, &chart, &owned, &link_key, mode)?;
            if statements.is_empty() {
                continue;
            }
            let onchain =
                load_onchain_candidates(&self.connection, &chart, &owned, network, txid, mode)?;
            matches.extend(match_txid_transfers(&statements, &onchain, clearing));
        }
        Ok(matches)
    }
}

fn touched_link_keys(
    connection: &Connection,
    dirty: Option<&DirtyUnits>,
) -> Result<BTreeSet<Vec<u8>>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT unit_key, link_key FROM journals WHERE unit_kind=?1 AND link_key IS NOT NULL",
        )
        .map_err(sql)?;
    let mut rows = statement.query([UNIT_KIND_STATEMENT_EVENT]).map_err(sql)?;
    let mut keys = BTreeSet::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let unit_key: Vec<u8> = row.get(0).map_err(sql)?;
        let link_key: Vec<u8> = row.get(1).map_err(sql)?;
        let include = match dirty {
            None => true,
            Some(dirty) => {
                dirty.units.contains(&(UNIT_KIND_STATEMENT_EVENT, unit_key))
                    || parse_txid_link_key(&link_key).is_some_and(|(network, txid)| {
                        dirty.networks.contains(network)
                            || dirty
                                .units
                                .contains(&(UNIT_KIND_BITCOIN_TX, txid.as_bytes().to_vec()))
                    })
            }
        };
        if include {
            keys.insert(link_key);
        }
    }
    Ok(keys)
}
