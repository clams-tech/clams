#![doc = "The causal order of Bitcoin journals sharing an instant in one repeatable read view."]

use std::collections::BTreeMap;

use bitcoin::{Transaction, Txid, consensus::deserialize};
use clams_ledger::{DateTime, JournalId, Utc};
use rusqlite::params;

use crate::{SqliteReadView, UNIT_KIND_BITCOIN_TX, api::StorageError, codec::map_sql_error};

impl SqliteReadView {
    #[doc = "Returns the report slots whose Bitcoin journal must change places with another journal to apply parents before children at the same instant. Independent transactions retain identity order when possible."]
    #[doc = "# Errors"]
    #[doc = "Fails on unreadable transactions, invalid journal identities or inconsistent stored dependencies."]
    pub fn bitcoin_journal_order(
        &self,
        network: &str,
        at: DateTime<Utc>,
    ) -> Result<BTreeMap<JournalId, JournalId>, StorageError> {
        let read = |error| map_sql_error("reading simultaneous Bitcoin journals", error);
        let mut statement = self.connection.prepare_cached(
            "SELECT journal_id,CAST(unit_key AS TEXT) FROM journals WHERE timestamp_seconds=?1 AND timestamp_nanos=?2 AND unit_kind=?3 AND canonical_entity_id>=?4 AND canonical_entity_id<?4 || char(127) ORDER BY journal_id"
        ).map_err(read)?;
        let mut records = statement
            .query(params![
                at.timestamp(),
                at.timestamp_subsec_nanos(),
                UNIT_KIND_BITCOIN_TX,
                format!("ce:v1:{network}:onchain-transaction:")
            ])
            .map_err(read)?;
        let mut ids = Vec::new();
        let mut positions = BTreeMap::<Txid, Vec<usize>>::new();
        while let Some(row) = records.next().map_err(read)? {
            let journal = JournalId::new(&row.get::<_, String>(0).map_err(read)?).map_err(
                StorageError::corrupt_because("invalid simultaneous journal identity"),
            )?;
            let txid = row.get::<_, String>(1).map_err(read)?.parse().map_err(
                StorageError::corrupt_because("invalid Bitcoin journal transaction"),
            )?;
            positions.entry(txid).or_default().push(ids.len());
            ids.push(journal);
        }
        if positions.len() < 2 {
            return Ok(BTreeMap::new());
        }
        let missing = || StorageError::Corruption("Bitcoin journal position is missing".into());
        let mut parents = vec![Vec::new(); ids.len()];
        for (txid, children) in &positions {
            if let Some(bytes) = crate::archive::chain_bytes(&self.connection, network, *txid)? {
                let tx: Transaction = deserialize(&bytes).map_err(
                    StorageError::corrupt_because("invalid archived Bitcoin transaction"),
                )?;
                for child in children {
                    parents.get_mut(*child).ok_or_else(missing)?.extend(
                        tx.input
                            .iter()
                            .filter_map(|input| positions.get(&input.previous_output.txid))
                            .flatten()
                            .copied(),
                    );
                }
            }
        }
        let order = clams_bitcoin::parent_first(&parents).ok_or_else(|| {
            StorageError::Corruption(
                "simultaneous Bitcoin journals contain a dependency cycle".into(),
            )
        })?;
        let mut slots = BTreeMap::new();
        for (slot, index) in ids.iter().zip(order) {
            let journal = ids.get(index).ok_or_else(missing)?;
            if slot != journal {
                slots.insert(slot.clone(), journal.clone());
            }
        }
        Ok(slots)
    }
}
