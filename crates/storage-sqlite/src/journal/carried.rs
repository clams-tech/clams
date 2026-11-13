#![doc = "The on-chain transactions whose stored journals a node reported or opened a channel for."]

use crate::api::StorageError;
use rusqlite::params;

use super::UNIT_KIND_BITCOIN_TX;
use crate::SqliteStorage;
use crate::codec::map_sql_error;

impl SqliteStorage {
    #[doc = "The transactions whose stored journals are channel or node-wallet journals of `network`, as unit keys."]
    #[doc = ""]
    #[doc = "Seeks the journal id index over the `channel:{network}:` and `node-wallet-` id ranges, so the read is"]
    #[doc = "proportional to the node journals rather than to every on-chain journal."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn node_journal_units(&self, network: &str) -> Result<Vec<Vec<u8>>, StorageError> {
        let sql = |error| map_sql_error("reading the node journal units", error);
        let mut select = self
            .connection
            .prepare_cached(
                "SELECT DISTINCT unit_key FROM journals WHERE +unit_kind = ?1 \
                 AND ((journal_id >= ?4 AND journal_id < ?5) OR (journal_id >= 'node-wallet-' AND journal_id < 'node-wallet.')) \
                 AND (journal_id LIKE ?2 OR journal_id LIKE ?3)",
            )
            .map_err(sql)?;
        let found = select
            .query_map(
                params![
                    UNIT_KIND_BITCOIN_TX,
                    format!("channel:{network}:%"),
                    format!("node-wallet-%:{network}:%"),
                    format!("channel:{network}:"),
                    format!("channel:{network};")
                ],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .map_err(sql)?;
        found.map(|row| row.map_err(sql)).collect()
    }
}
