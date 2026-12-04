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

#[doc = "How a 32-byte payment hash becomes a movement link key."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PaymentHashKeyFormat<'a> {
    #[doc = "UTF-8 bytes of the prefix followed by the lowercase hex of the 32-byte payment hash."]
    PrefixedLowerHex(&'a str),
    #[doc = "The raw 32-byte payment hash."]
    RawBytes,
}

#[doc = "How payment-hash link keys are written: the caller owns the key format."]
#[derive(Clone, Copy, Debug)]
pub struct PaymentHashKeys<'a> {
    #[doc = "Format of the default link key for a record that names only a payment hash."]
    pub format: PaymentHashKeyFormat<'a>,
    #[doc = "Records whose key is not their payment hash, such as invoices settled by an AMP set."]
    pub overrides: &'a [RecordKeyOverride],
}

pub(super) fn write_hash_keys(
    transaction: &rusqlite::Connection,
    part: &Part,
    stamp: &Stamp,
    hashes: PaymentHashKeys<'_>,
) -> Result<(), StorageError> {
    validate_hash_lengths(transaction, part, stamp)?;
    let had_overrides = write_hash_overrides(transaction, part, stamp, hashes.overrides)?;
    write_default_hash_keys(transaction, part, stamp, hashes.format, had_overrides)
}

fn validate_hash_lengths(
    transaction: &rusqlite::Connection,
    part: &Part,
    stamp: &Stamp,
) -> Result<(), StorageError> {
    let bad_hash = transaction
        .prepare_cached(&format!(
            "SELECT 1 FROM {} \
             WHERE connection_id = ?1 AND revision > ?2 \
             AND payment_hash IS NOT NULL AND length(payment_hash) != 32 \
             LIMIT 1",
            part.table
        ))
        .and_then(|mut statement| statement.exists(params![stamp.connection, stamp.after]))
        .map_err(|error| map_sql_error("validating stored payment hash lengths", error))?;
    if bad_hash {
        return Err(StorageError::Corruption(
            "stored payment hash is not 32 bytes".to_owned(),
        ));
    }
    Ok(())
}

fn write_hash_overrides(
    transaction: &rusqlite::Connection,
    part: &Part,
    stamp: &Stamp,
    overrides: &[RecordKeyOverride],
) -> Result<bool, StorageError> {
    let mut insert = transaction
        .prepare_cached(
            "INSERT OR IGNORE INTO movement_link_keys(movement_key, key_kind, key) \
             VALUES(?3, ?1, ?2)",
        )
        .map_err(|error| map_sql_error("preparing record hash keys", error))?;
    let mut had_overrides = false;
    for item in overrides.iter().filter(|item| item.origin == part.origin) {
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
            had_overrides = true;
        }
    }
    Ok(had_overrides)
}

fn write_default_hash_keys(
    transaction: &rusqlite::Connection,
    part: &Part,
    stamp: &Stamp,
    format: PaymentHashKeyFormat<'_>,
    had_overrides: bool,
) -> Result<(), StorageError> {
    let origin = u8::try_from(part.origin).map_err(StorageError::corrupt_because(
        "movement origin code is out of byte range",
    ))?;
    let skip_overridden = if had_overrides {
        " AND NOT EXISTS (SELECT 1 FROM movement_link_keys k \
          WHERE k.movement_key = m.movement_key AND k.key_kind = ?3)"
    } else {
        ""
    };
    match format {
        PaymentHashKeyFormat::PrefixedLowerHex(prefix) => {
            let mut bulk = transaction
                .prepare_cached(&format!(
                    "INSERT OR IGNORE INTO movement_link_keys(movement_key, key_kind, key) \
                     SELECT m.movement_key, ?3, CAST(?4 || lower(hex(s.payment_hash)) AS BLOB) \
                     FROM {} s \
                     JOIN movements m ON m.connection_id = s.connection_id \
                     AND m.movement_id = CAST(x'{origin:02x}' || s.provider_id AS BLOB) \
                     WHERE s.connection_id = ?1 AND s.revision > ?2 \
                     AND s.payment_hash IS NOT NULL{skip_overridden}",
                    part.table
                ))
                .map_err(|error| map_sql_error("preparing record hash key insert", error))?;
            bulk.execute(params![stamp.connection, stamp.after, PAYMENT_HASH, prefix])
                .map_err(|error| map_sql_error("storing record hash keys", error))?;
        }
        PaymentHashKeyFormat::RawBytes => {
            let mut bulk = transaction
                .prepare_cached(&format!(
                    "INSERT OR IGNORE INTO movement_link_keys(movement_key, key_kind, key) \
                     SELECT m.movement_key, ?3, s.payment_hash \
                     FROM {} s \
                     JOIN movements m ON m.connection_id = s.connection_id \
                     AND m.movement_id = CAST(x'{origin:02x}' || s.provider_id AS BLOB) \
                     WHERE s.connection_id = ?1 AND s.revision > ?2 \
                     AND s.payment_hash IS NOT NULL{skip_overridden}",
                    part.table
                ))
                .map_err(|error| map_sql_error("preparing record hash key insert", error))?;
            bulk.execute(params![stamp.connection, stamp.after, PAYMENT_HASH])
                .map_err(|error| map_sql_error("storing record hash keys", error))?;
        }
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
