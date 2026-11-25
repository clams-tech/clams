#![doc = "Finds the journal units on either side of a txid or payment-hash transfer link, for incremental builds."]

use std::collections::BTreeSet;

use clams_journal::decisions::TransferLinkKey;
use rusqlite::params;

use super::{linked_journals, sql};
use crate::SqliteStorage;
use crate::api::StorageError;

const HASH_PREFIX: &[u8] = b"hash:";
const HASH_HEX: usize = 64;

#[doc = "The lowercase payment hash a Lightning payment-hash unit key settles under, or `None` for any other"]
#[doc = "correlation such as an AMP set or a grouped payment."]
#[must_use]
pub fn lightning_payment_hash(unit_key: &[u8]) -> Option<&str> {
    let suffix = HASH_PREFIX.len().checked_add(HASH_HEX)?;
    let (_, tail) = unit_key.split_at_checked(unit_key.len().checked_sub(suffix)?)?;
    let hex = tail.strip_prefix(HASH_PREFIX)?;
    if !hex
        .iter()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let Ok(text) = std::str::from_utf8(hex) else {
        return None;
    };
    Some(text)
}

impl SqliteStorage {
    #[doc = "Returns the distinct `journals.link_key` values currently stored on journals of `units`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn link_keys_of_units(
        &self,
        units: &BTreeSet<(i64, Vec<u8>)>,
    ) -> Result<Vec<Vec<u8>>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT DISTINCT link_key FROM journals WHERE unit_kind=?1 \
                 AND substr(unit_key,-16)=substr(?2,-16) AND unit_key=?2 AND link_key IS NOT NULL",
            )
            .map_err(sql)?;
        let mut keys = BTreeSet::new();
        for (kind, key) in units {
            let rows = statement
                .query_map(params![kind, key], |row| row.get::<_, Vec<u8>>(0))
                .map_err(sql)?;
            for link_key in rows {
                keys.insert(link_key.map_err(sql)?);
            }
        }
        Ok(keys.into_iter().collect())
    }

    #[doc = "Returns the units of journals whose stored link key names a txid in `txids` or a txid on one of"]
    #[doc = "`networks`, or a payment hash in `payment_hashes`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn units_for_transfer_links(
        &self,
        txids: &BTreeSet<String>,
        payment_hashes: &BTreeSet<String>,
        networks: &BTreeSet<String>,
    ) -> Result<Vec<(i64, Vec<u8>)>, StorageError> {
        if txids.is_empty() && payment_hashes.is_empty() && networks.is_empty() {
            return Ok(Vec::new());
        }
        let mut units = BTreeSet::new();
        for (unit_kind, unit_key, link_key) in linked_journals(&self.connection)? {
            let linked = match TransferLinkKey::parse(&link_key) {
                Some(TransferLinkKey::Txid { network, txid }) => {
                    txids.contains(txid) || networks.contains(network)
                }
                Some(TransferLinkKey::PaymentHash { hash, .. }) => payment_hashes.contains(hash),
                None => false,
            };
            if linked {
                units.insert((unit_kind, unit_key));
            }
        }
        Ok(units.into_iter().collect())
    }
}
