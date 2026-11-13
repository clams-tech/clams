#![doc = "Payment-hash link keys of record movements, keyed by the caller."]

use super::{PAYMENT_HASH, Part, Stamp};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, params};

#[doc = "A payment-hash link key the caller computed for one record, replacing the default key of its payment-hash column."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordKeyOverride {
    #[doc = "Origin code of the record, such as [`LN_INVOICE_ORIGIN`]."]
    pub origin: u32,
    #[doc = "Provider id of the record."]
    pub provider_id: Vec<u8>,
    #[doc = "The link key."]
    pub key: Vec<u8>,
}

#[doc = "How payment-hash link keys are written: the caller owns the key format."]
#[derive(Clone, Copy, Debug)]
pub struct PaymentHashKeys<'a> {
    #[doc = "Key of a record that names only a payment hash."]
    pub from_hash: fn(&[u8; 32]) -> Vec<u8>,
    #[doc = "Records whose key is not their payment hash, such as invoices settled by an AMP set."]
    pub overrides: &'a [RecordKeyOverride],
}

pub(super) fn write_hash_keys(
    transaction: &rusqlite::Connection,
    part: &Part,
    stamp: &Stamp,
    hashes: PaymentHashKeys<'_>,
) -> Result<(), StorageError> {
    let mut insert = transaction
        .prepare_cached(
            "INSERT OR IGNORE INTO movement_link_keys(movement_key, key_kind, key) \
             VALUES(?3, ?1, ?2)",
        )
        .map_err(|error| map_sql_error("preparing record hash keys", error))?;
    let mut overridden = std::collections::BTreeSet::new();
    for item in hashes
        .overrides
        .iter()
        .filter(|item| item.origin == part.origin)
    {
        let id = hash_movement_id(part.origin, &item.provider_id);
        let movement_key = transaction
            .prepare_cached(
                "SELECT movement_key FROM movements WHERE connection_id = ?1 AND movement_id = ?2",
            )
            .and_then(|mut statement| {
                statement
                    .query_row(params![stamp.connection, id], |row| row.get::<_, i64>(0))
                    .optional()
            })
            .map_err(|error| map_sql_error("checking an overridden record movement", error))?;
        if let Some(movement_key) = movement_key {
            insert
                .execute(params![PAYMENT_HASH, item.key, movement_key])
                .map_err(|error| map_sql_error("storing record hash keys", error))?;
            overridden.insert(item.provider_id.as_slice());
        }
    }
    let mut select = transaction
        .prepare_cached(&format!(
            "SELECT s.provider_id, s.payment_hash, m.movement_key FROM {} s \
             JOIN movements m ON m.connection_id = s.connection_id \
             AND m.movement_id = CAST(char({}) || s.provider_id AS BLOB) \
             WHERE s.connection_id = ?1 AND s.revision > ?2 AND s.payment_hash IS NOT NULL",
            part.table, part.origin
        ))
        .map_err(|error| map_sql_error("reading record payment hashes", error))?;
    let mut rows = select
        .query(params![stamp.connection, stamp.after])
        .map_err(|error| map_sql_error("reading record payment hashes", error))?;
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading record payment hashes", error))?
    {
        let provider: Vec<u8> = row
            .get(0)
            .map_err(|error| map_sql_error("reading record payment hashes", error))?;
        if overridden.contains(provider.as_slice()) {
            continue;
        }
        let hash: Vec<u8> = row
            .get(1)
            .map_err(|error| map_sql_error("reading record payment hashes", error))?;
        let hash = <[u8; 32]>::try_from(hash.as_slice()).map_err(StorageError::corrupt_because(
            "stored payment hash is not 32 bytes",
        ))?;
        insert
            .execute(params![
                PAYMENT_HASH,
                (hashes.from_hash)(&hash),
                row.get::<_, i64>(2)
                    .map_err(|error| map_sql_error("reading a record movement key", error))?
            ])
            .map_err(|error| map_sql_error("storing record hash keys", error))?;
    }
    Ok(())
}

fn hash_movement_id(origin: u32, provider_id: &[u8]) -> Vec<u8> {
    let mut id = vec![u8::try_from(origin).unwrap_or(u8::MAX)];
    id.extend_from_slice(provider_id);
    id
}

#[doc = "A settled invoice whose HTLCs all belong to one AMP set, as the sync stored it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AmpInvoice {
    #[doc = "Provider id of the invoice."]
    pub provider_id: Vec<u8>,
    #[doc = "The AMP set its HTLCs belong to."]
    pub set_id: [u8; 32],
    #[doc = "The payment address the invoice names, when it names one."]
    pub payment_address: Option<[u8; 32]>,
}

fn array32(column: &[u8]) -> Result<[u8; 32], StorageError> {
    <[u8; 32]>::try_from(column).map_err(StorageError::corrupt_because(
        "stored AMP identity is not 32 bytes",
    ))
}

impl SqliteStorage {
    #[doc = "The connection's settled AMP invoices stamped after `revision`, in provider-id order."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a stored identity that is not 32 bytes."]
    pub fn amp_invoices(
        &self,
        connection_id: ConnectionId,
        revision: u64,
    ) -> Result<Vec<AmpInvoice>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT provider_id, amp_set_id, amp_payment_address FROM ln_invoices \
                 WHERE connection_id = ?1 AND revision > ?2 AND state = 1 AND amp_set_id IS NOT NULL \
                 ORDER BY provider_id",
            )
            .map_err(|error| map_sql_error("reading AMP invoices", error))?;
        let rows = statement
            .query_map(params![connection_blob(connection_id), revision], |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Option<Vec<u8>>>(2)?,
                ))
            })
            .map_err(|error| map_sql_error("reading AMP invoices", error))?;
        rows.map(|row| {
            let (provider_id, set_id, address) =
                row.map_err(|error| map_sql_error("reading an AMP invoice", error))?;
            Ok(AmpInvoice {
                provider_id,
                set_id: array32(&set_id)?,
                payment_address: address.as_deref().map(array32).transpose()?,
            })
        })
        .collect()
    }
}
