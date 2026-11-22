#![doc = "Reads bodies and confirmation coordinates for selected Liquid transactions."]

use crate::api::{StorageError, archive::LiquidHistoryRow};
use crate::codec::{SQLITE_VARIABLE_CHUNK, connection_blob, map_sql_error, placeholders};
use clams_ledger::ConnectionId;
use rusqlite::{Row, ToSql, params_from_iter};
use std::collections::BTreeMap;

impl crate::SqliteReadView {
    #[doc = "Reads retained Liquid bodies by network and transaction ID in bounded SQL batches."]
    #[doc = "# Errors"]
    #[doc = "Returns database errors."]
    pub fn liquid_archive_bodies(
        &self,
        network: &str,
        ids: &[[u8; 32]],
    ) -> Result<BTreeMap<[u8; 32], Vec<u8>>, StorageError> {
        let mut bodies = BTreeMap::new();
        self.selected_liquid_rows(
            "SELECT txid,tx FROM liquid_transactions WHERE network=? AND txid",
            &[&network],
            ids,
            |row| {
                bodies.insert(row.get(0)?, row.get(1)?);
                Ok(())
            },
        )?;
        Ok(bodies)
    }

    #[doc = "Reads the selected wallet transactions' retained Liquid block coordinates in bounded SQL batches."]
    #[doc = "# Errors"]
    #[doc = "Returns database errors."]
    pub fn liquid_archive_confirmations(
        &self,
        wallet: ConnectionId,
        network: &str,
        ids: &[[u8; 32]],
    ) -> Result<BTreeMap<[u8; 32], crate::LiquidHeader>, StorageError> {
        let mut headers = BTreeMap::new();
        self.selected_liquid_rows(
            "SELECT ct.txid,ct.height,COALESCE(h.hash,ct.statement_hash),COALESCE(h.time,ct.statement_time) \
             FROM connection_transactions ct LEFT JOIN liquid_headers h ON h.network=? AND h.height=ct.height \
             WHERE ct.connection_id=? AND (h.hash IS NOT NULL OR ct.statement_hash IS NOT NULL) AND ct.txid",
            &[&network, &connection_blob(wallet)], ids, |row| {
                headers.insert(row.get(0)?, crate::LiquidHeader { height: row.get(1)?, hash: row.get(2)?, time: row.get(3)?, header: None });
                Ok(())
            })?;
        Ok(headers)
    }

    #[doc = "Reads attached confirmations for a bounded selected set of transaction identities."]
    #[doc = "# Errors"]
    #[doc = "Rejects oversized input and returns database errors."]
    pub fn liquid_archive_selected(
        &self,
        connection: ConnectionId,
        txids: &[[u8; 32]],
    ) -> Result<Vec<LiquidHistoryRow>, StorageError> {
        super::lookup_bound(txids.len())?;
        let mut heights = BTreeMap::<[u8; 32], u32>::new();
        self.selected_liquid_rows(
            "SELECT txid,height FROM connection_transactions WHERE connection_id=? AND txid",
            &[&connection_blob(connection)],
            txids,
            |row| {
                heights.insert(row.get(0)?, row.get(1)?);
                Ok(())
            },
        )?;
        Ok(txids
            .iter()
            .filter_map(|txid| {
                heights.get(txid).map(|height| LiquidHistoryRow {
                    txid: *txid,
                    height: *height,
                })
            })
            .collect())
    }

    fn selected_liquid_rows(
        &self,
        select: &str,
        scope: &[&dyn ToSql],
        ids: &[[u8; 32]],
        mut read: impl FnMut(&Row<'_>) -> rusqlite::Result<()>,
    ) -> Result<(), StorageError> {
        let sql = |error| map_sql_error("reading selected Liquid transactions", error);
        for batch in ids.chunks(SQLITE_VARIABLE_CHUNK) {
            let keys = placeholders(batch.len());
            let mut statement = self
                .connection
                .prepare_cached(&format!("{select} IN ({keys})"))
                .map_err(sql)?;
            let params = scope
                .iter()
                .copied()
                .chain(batch.iter().map(|key| -> &dyn ToSql { key }));
            let mut rows = statement.query(params_from_iter(params)).map_err(sql)?;
            while let Some(row) = rows.next().map_err(sql)? {
                read(row).map_err(sql)?;
            }
        }
        Ok(())
    }
}
