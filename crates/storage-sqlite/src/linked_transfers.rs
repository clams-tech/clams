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
    CandidateMode, clearing_account, load_chart, load_settlement_candidates,
    load_statement_candidates,
};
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
    let mut matches = Vec::new();
    for link_key in keys {
        let Some(key) = TransferLinkKey::parse(link_key) else {
            continue;
        };
        let statements =
            load_statement_candidates(connection, (&chart, &owned), link_key, mode(clearing))?;
        if statements.is_empty() {
            continue;
        }
        let settlements = load_settlement_candidates(
            connection,
            (&chart, &owned),
            (key, &statements),
            mode(clearing),
        )?;
        matches.extend(match_linked_transfers(&statements, &settlements, clearing));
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
    let hashes = dirty.map_or_else(BTreeSet::new, |dirty| {
        dirty
            .units
            .iter()
            .filter(|(kind, _)| *kind == UNIT_KIND_LIGHTNING_HASH)
            .filter_map(|(_, key)| lightning_payment_hash(key))
            .collect::<BTreeSet<_>>()
    });
    let mut keys = BTreeSet::new();
    for (unit_kind, unit_key, link_key) in linked_journals(connection)? {
        let include = dirty.is_none_or(|dirty| {
            dirty.units.contains(&(unit_kind, unit_key))
                || match TransferLinkKey::parse(&link_key) {
                    Some(TransferLinkKey::Txid { network, txid }) => {
                        dirty.networks.contains(network)
                            || dirty
                                .units
                                .contains(&(UNIT_KIND_BITCOIN_TX, txid.as_bytes().to_vec()))
                    }
                    Some(TransferLinkKey::PaymentHash { hash, .. }) => hashes.contains(hash),
                    None => false,
                }
        });
        if include {
            keys.insert(link_key);
        }
    }
    Ok(keys)
}
