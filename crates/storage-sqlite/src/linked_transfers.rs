#![doc = "Reads and applies native txid- and payment-hash-linked statement transfer correlations over stored journals."]

mod candidates;
mod units;

use std::collections::BTreeSet;

use clams_journal::artifact::DirtyUnits;
use clams_journal::decisions::{LinkedTransferMatch, TransferLinkKey, match_linked_transfers};
use rusqlite::{Connection, params};

use crate::api::StorageError;
use crate::codec::{account_blob, map_sql_error};
use crate::{SqliteReadView, SqliteStorage, UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIGHTNING_HASH};

use candidates::{
    CandidateMode, clearing_account, lightning_unit_key, load_chart,
    load_lightning_settlements_batch, load_onchain_settlements_batch,
    load_statement_candidates_batch,
};
use units::active_connection_networks;
pub use units::lightning_payment_hash;

fn sql(error: rusqlite::Error) -> StorageError {
    map_sql_error("correlating linked transfers", error)
}

#[doc = "The `(unit_kind, unit_key, link_key)` of a journal carrying a link key."]
type LinkedJournal = (i64, Vec<u8>, Vec<u8>);

#[doc = "Every distinct `(unit_kind, unit_key, link_key)` of a journal carrying a link key."]
fn linked_journals(connection: &Connection) -> Result<Vec<LinkedJournal>, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT DISTINCT unit_kind, unit_key, link_key FROM journals WHERE link_key IS NOT NULL",
        )
        .map_err(sql)?;
    let mut rows = statement.query([]).map_err(sql)?;
    let mut linked = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        linked.push((
            row.get(0).map_err(sql)?,
            row.get(1).map_err(sql)?,
            row.get(2).map_err(sql)?,
        ));
    }
    Ok(linked)
}

#[doc = "The matches of every key in `keys`, read in `mode`."]
fn matches_of(
    connection: &Connection,
    keys: &BTreeSet<Vec<u8>>,
    mode: impl Fn(clams_ledger::AccountId) -> CandidateMode,
) -> Result<Vec<LinkedTransferMatch>, StorageError> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let Some(clearing) = clearing_account(connection)? else {
        return Ok(Vec::new());
    };
    let (chart, owned) = load_chart(connection)?;
    let mode = mode(clearing);
    let key_list = keys.iter().cloned().collect::<Vec<_>>();
    let mut statements_by_key =
        load_statement_candidates_batch(connection, (&chart, &owned), &key_list, mode)?;
    if statements_by_key.is_empty() {
        return Ok(Vec::new());
    }
    let mut onchain_entities = BTreeSet::new();
    let mut lightning_units = BTreeSet::new();
    for (raw_key, statements) in &statements_by_key {
        match TransferLinkKey::parse(raw_key) {
            Some(TransferLinkKey::Txid { network, txid }) => {
                onchain_entities.insert(format!("ce:v1:{network}:onchain-transaction:{txid}"));
            }
            Some(TransferLinkKey::PaymentHash { network, hash }) => {
                for candidate in statements {
                    lightning_units.insert(lightning_unit_key(network, candidate.asset, hash));
                }
            }
            None => {}
        }
    }
    let onchain_list = onchain_entities.into_iter().collect::<Vec<_>>();
    let lightning_list = lightning_units.into_iter().collect::<Vec<_>>();
    let mut onchain_by_entity =
        load_onchain_settlements_batch(connection, (&chart, &owned), &onchain_list, mode)?;
    let mut lightning_by_unit =
        load_lightning_settlements_batch(connection, (&chart, &owned), &lightning_list, mode)?;
    let mut matches = Vec::new();
    for (raw_key, statements) in &mut statements_by_key {
        let Some(key) = TransferLinkKey::parse(raw_key) else {
            continue;
        };
        let settlements = match key {
            TransferLinkKey::Txid { network, txid } => onchain_by_entity
                .remove(&format!("ce:v1:{network}:onchain-transaction:{txid}"))
                .unwrap_or_default(),
            TransferLinkKey::PaymentHash { network, hash } => {
                let assets = statements
                    .iter()
                    .map(|candidate| candidate.asset)
                    .collect::<BTreeSet<_>>();
                let mut rows = Vec::new();
                for asset in assets {
                    let unit = lightning_unit_key(network, asset, hash);
                    if let Some(unit_rows) = lightning_by_unit.remove(&unit) {
                        rows.extend(unit_rows);
                    }
                }
                rows
            }
        };
        matches.extend(match_linked_transfers(statements, &settlements, clearing));
    }
    Ok(matches)
}

impl SqliteStorage {
    #[doc = "Reclassifies uniquely matched statement and settlement counterlegs sharing a txid or payment-hash"]
    #[doc = "link key to `InternalTransferClearing` inside the active process transaction: every key without"]
    #[doc = "`dirty`, otherwise the keys of dirty journals and of dirty on-chain or Lightning counterlegs."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database or chart corruption errors."]
    pub fn correlate_linked_transfers(
        &self,
        dirty: Option<&DirtyUnits>,
    ) -> Result<(), StorageError> {
        let keys = touched_link_keys(&self.connection, dirty)?;
        let matches = matches_of(&self.connection, &keys, |_| CandidateMode::RawUnlinked)?;
        let Some(clearing) = clearing_account(&self.connection)? else {
            return Ok(());
        };
        let clearing_bytes = account_blob(clearing);
        let mut update = self
            .connection
            .prepare_cached(
                "UPDATE postings SET account_id=?1 WHERE journal_key=(SELECT journal_key FROM journals WHERE journal_id=?2) AND line_key=(SELECT line_key FROM posting_lines WHERE line_id=?3)",
            )
            .map_err(sql)?;
        for matched in matches {
            for line in [&matched.departure, &matched.arrival] {
                crate::journal::rollups::reclassify_posting(
                    &self.connection,
                    line.journal_id.as_str(),
                    line.line_id.as_str(),
                    clearing_bytes,
                )?;
                update
                    .execute(params![
                        clearing_bytes.as_slice(),
                        line.journal_id.as_str(),
                        line.line_id.as_str(),
                    ])
                    .map_err(sql)?;
            }
        }
        Ok(())
    }
}

impl SqliteReadView {
    #[doc = "Returns active native txid- and payment-hash-linked transfers for `network`, respecting event"]
    #[doc = "exclusions and account overrides in this repeatable read snapshot."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database or chart corruption errors."]
    pub fn linked_transfer_matches(
        &self,
        network: &str,
    ) -> Result<Vec<LinkedTransferMatch>, StorageError> {
        let keys = linked_journals(&self.connection)?
            .into_iter()
            .map(|(_, _, key)| key)
            .filter(|key| TransferLinkKey::parse(key).is_some_and(|key| key.network() == network))
            .collect();
        matches_of(&self.connection, &keys, CandidateMode::EffectiveClearing)
    }
}

fn touched_link_keys(
    connection: &Connection,
    dirty: Option<&DirtyUnits>,
) -> Result<BTreeSet<Vec<u8>>, StorageError> {
    let Some(dirty) = dirty else {
        return Ok(linked_journals(connection)?
            .into_iter()
            .map(|(_, _, link_key)| link_key)
            .collect());
    };
    if dirty.networks.is_empty() {
        touched_link_keys_from_units(connection, dirty)
    } else {
        touched_link_keys_with_networks(connection, dirty)
    }
}

fn touched_link_keys_with_networks(
    connection: &Connection,
    dirty: &DirtyUnits,
) -> Result<BTreeSet<Vec<u8>>, StorageError> {
    let hashes = dirty
        .units
        .iter()
        .filter(|(kind, _)| *kind == UNIT_KIND_LIGHTNING_HASH)
        .filter_map(|(_, key)| lightning_payment_hash(key))
        .collect::<BTreeSet<_>>();
    let mut keys = BTreeSet::new();
    for (unit_kind, unit_key, link_key) in linked_journals(connection)? {
        let include = dirty.units.contains(&(unit_kind, unit_key))
            || match TransferLinkKey::parse(&link_key) {
                Some(TransferLinkKey::Txid { network, txid }) => {
                    dirty.networks.contains(network)
                        || dirty
                            .units
                            .contains(&(UNIT_KIND_BITCOIN_TX, txid.as_bytes().to_vec()))
                }
                Some(TransferLinkKey::PaymentHash { hash, .. }) => hashes.contains(hash),
                None => false,
            };
        if include {
            keys.insert(link_key);
        }
    }
    Ok(keys)
}

fn collect_probe_keys(
    active_networks: &[String],
    unit_kind: i64,
    unit_key: &[u8],
    probe_keys: &mut Vec<Vec<u8>>,
) {
    if unit_kind == UNIT_KIND_BITCOIN_TX
        && let Ok(txid) = std::str::from_utf8(unit_key)
    {
        for network in active_networks {
            probe_keys.push(TransferLinkKey::Txid { network, txid }.to_bytes());
        }
    } else if unit_kind == UNIT_KIND_LIGHTNING_HASH
        && let Some(hash) = lightning_payment_hash(unit_key)
    {
        for network in active_networks {
            probe_keys.push(TransferLinkKey::PaymentHash { network, hash }.to_bytes());
        }
    }
}

fn touched_link_keys_from_units(
    connection: &Connection,
    dirty: &DirtyUnits,
) -> Result<BTreeSet<Vec<u8>>, StorageError> {
    let mut keys = BTreeSet::new();
    let mut unit_stmt = connection
        .prepare_cached(
            "SELECT DISTINCT link_key FROM journals WHERE unit_kind=?1 AND unit_key=?2 AND link_key IS NOT NULL",
        )
        .map_err(sql)?;
    let mut probe_keys = Vec::new();
    let active_networks = active_connection_networks(connection)?;
    for (unit_kind, unit_key) in &dirty.units {
        let rows = unit_stmt
            .query_map(params![unit_kind, unit_key], |row| row.get::<_, Vec<u8>>(0))
            .map_err(sql)?;
        for link_key in rows {
            keys.insert(link_key.map_err(sql)?);
        }
        collect_probe_keys(&active_networks, *unit_kind, unit_key, &mut probe_keys);
    }
    for chunk in probe_keys.chunks(250) {
        let sql_str = format!(
            "SELECT DISTINCT link_key FROM journals WHERE link_key IN ({})",
            crate::codec::placeholders(chunk.len())
        );
        let mut stmt = connection.prepare(&sql_str).map_err(sql)?;
        let params = chunk
            .iter()
            .map(|key| rusqlite::types::Value::Blob(key.clone()))
            .collect::<Vec<_>>();
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params), |row| {
                row.get::<_, Vec<u8>>(0)
            })
            .map_err(sql)?;
        for link_key in rows {
            keys.insert(link_key.map_err(sql)?);
        }
    }
    Ok(keys)
}
