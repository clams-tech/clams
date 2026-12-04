#![doc = "Typed Liquid output amounts stored once in the shared chain output archive."]

use bitcoin::{Txid, hashes::Hash as _};
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use crate::{LiquidOpenedOutput, SqliteReadView, api::StorageError, codec::map_sql_error};

pub(super) fn write(
    transaction: &Transaction<'_>,
    network: &str,
    outputs: &[LiquidOpenedOutput],
) -> Result<usize, StorageError> {
    super::chain_write::each(outputs, |output| {
        super::chain_write::run(
            transaction,
            "storing opened Liquid output",
            "INSERT INTO chain_prevouts(network,txid,vout,value,native_asset,script,wallet_opened) VALUES(?1,?2,?3,?4,?5,?6,?7) \
             ON CONFLICT(network,txid,vout) DO UPDATE SET value=excluded.value,native_asset=excluded.native_asset,script=excluded.script,wallet_opened=excluded.wallet_opened \
             WHERE excluded.wallet_opened >= wallet_opened AND (value IS NOT excluded.value OR native_asset IS NOT excluded.native_asset OR script IS NOT excluded.script OR wallet_opened != excluded.wallet_opened)",
            params![
                network,
                output.txid.to_byte_array(),
                output.vout,
                crate::write::to_sql_u64(output.value, "opened Liquid output value")?,
                output.asset,
                output.script,
                output.wallet_opened
            ],
        )
    })
}

pub(super) fn read(
    connection: &Connection,
    network: &str,
    txid: Txid,
    vout: u32,
) -> Result<Option<LiquidOpenedOutput>, StorageError> {
    let row = connection
        .query_row(
            "SELECT native_asset,value,script,wallet_opened FROM chain_prevouts WHERE network=?1 AND txid=?2 AND vout=?3 AND native_asset IS NOT NULL",
            params![network, txid.to_byte_array(), vout],
            |row| {
                Ok((
                    row.get::<_, [u8; 32]>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|error| map_sql_error("reading opened Liquid output", error))?;
    row.map(|(asset, value, script, wallet_opened)| {
        let value = u64::try_from(value).map_err(StorageError::corrupt_because(
            "stored Liquid output value is negative",
        ))?;
        Ok(LiquidOpenedOutput {
            txid,
            vout,
            wallet_opened,
            asset,
            value,
            script,
        })
    })
    .transpose()
}

impl SqliteReadView {
    #[doc = "Reads an acquired native asset and amount without accessing viewing credentials."]
    #[doc = "# Errors"]
    #[doc = "Returns database or malformed-record errors."]
    pub fn liquid_opened_output(
        &self,
        network: &str,
        txid: Txid,
        vout: u32,
    ) -> Result<Option<LiquidOpenedOutput>, StorageError> {
        read(&self.connection, network, txid, vout)
    }
}

pub(super) fn stamp_shared(
    transaction: &Transaction<'_>,
    checkpoint: &crate::LiquidCheckpoint,
) -> Result<(), StorageError> {
    let mut statement=transaction.prepare_cached("UPDATE connection_transactions SET revision=(SELECT data_revision+1 FROM root_state WHERE singleton=1) WHERE txid=?1 AND connection_id IN (SELECT id FROM connections WHERE kind='liquid-descriptor') RETURNING connection_id")
        .map_err(|error|map_sql_error("marking opened Liquid transaction changed",error))?;
    let mut owners = std::collections::BTreeSet::new();
    for item in &checkpoint.connection_transactions {
        let rows = statement
            .query_map(params![item.txid.to_byte_array()], |row| {
                row.get::<_, Vec<u8>>(0)
            })
            .map_err(|error| map_sql_error("reading changed Liquid transaction owners", error))?;
        for row in rows {
            let owner = crate::codec::decode_connection(
                &row.map_err(|error| map_sql_error("reading changed Liquid owner", error))?,
            )?;
            if owner != checkpoint.connection_id {
                owners.insert(owner);
            }
        }
    }
    for owner in owners {
        transaction
            .execute(
                "UPDATE connections SET data_revision=data_revision+1 WHERE id=?1",
                params![crate::codec::connection_blob(owner)],
            )
            .map_err(|error| map_sql_error("marking shared Liquid amounts changed", error))?;
    }
    Ok(())
}
