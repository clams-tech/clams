#![doc = r" Persistence of exchange rate batches and archive coverage."]

use crate::api::StorageError;
use crate::api::rates::{ExchangeRateRecord, RateBatchRecord, RatePersistReceipt};
use rusqlite::{Statement, Transaction, params};

use super::codec::{decode_rate, granularity_code, is_archive, source_code, sql};
use crate::SqliteStorage;
use crate::write::begin_write;

const SELECT_RATE: &str = "SELECT at_seconds, price, granularity, source FROM exchange_rates WHERE pair = ?1 AND at_seconds = ?2";
const UPSERT_RATE: &str = "INSERT OR REPLACE INTO exchange_rates(pair, at_seconds, price, granularity, source) VALUES(?1, ?2, ?3, ?4, ?5)";
const ADVANCE_ARCHIVE: &str = "INSERT INTO exchange_rate_archives(pair, archive_through) VALUES(?1, ?2)
     ON CONFLICT(pair) DO UPDATE SET archive_through = max(archive_through, excluded.archive_through)";

impl SqliteStorage {
    #[doc = r" Durably stores a validated batch in one transaction and updates coverage."]
    #[doc = r""]
    #[doc = r" Repeating a batch changes nothing. A rate at an already stored timestamp is replaced"]
    #[doc = r" only when its value or provenance differs, and the receipt counts each outcome. An"]
    #[doc = r" archive batch advances the archive end. Nothing from a failed batch is visible."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an invalid batch and reports backend failures without partial effects."]
    pub fn persist_rate_batch(
        &mut self,
        batch: &RateBatchRecord,
    ) -> Result<RatePersistReceipt, StorageError> {
        batch.validate()?;
        let transaction = begin_write(&mut self.connection, "persisting exchange rates")?;
        let receipt = write_rates(&transaction, batch)?;
        if let (true, Some(last)) = (is_archive(batch.kind), batch.rates.last()) {
            transaction
                .execute(ADVANCE_ARCHIVE, params![batch.pair, last.at_unix_seconds])
                .map_err(sql)?;
        }
        transaction.commit().map_err(sql)?;
        Ok(receipt)
    }
}

fn write_rates(
    transaction: &Transaction<'_>,
    batch: &RateBatchRecord,
) -> Result<RatePersistReceipt, StorageError> {
    let mut select = transaction.prepare_cached(SELECT_RATE).map_err(sql)?;
    let mut upsert = transaction.prepare_cached(UPSERT_RATE).map_err(sql)?;
    let mut receipt = RatePersistReceipt::default();
    for rate in &batch.rates {
        match stored(&mut select, &batch.pair, rate.at_unix_seconds)? {
            Some(existing) if existing == *rate => {
                receipt.unchanged = receipt.unchanged.saturating_add(1);
            }
            Some(_replaced) => {
                insert(&mut upsert, &batch.pair, rate)?;
                receipt.replaced = receipt.replaced.saturating_add(1);
            }
            None => {
                insert(&mut upsert, &batch.pair, rate)?;
                receipt.inserted = receipt.inserted.saturating_add(1);
            }
        }
    }
    Ok(receipt)
}

fn stored(
    select: &mut Statement<'_>,
    pair: &str,
    at_unix_seconds: i64,
) -> Result<Option<ExchangeRateRecord>, StorageError> {
    let mut rows = select.query(params![pair, at_unix_seconds]).map_err(sql)?;
    let Some(row) = rows.next().map_err(sql)? else {
        return Ok(None);
    };
    let price: String = row.get(1).map_err(sql)?;
    decode_rate(
        row.get(0).map_err(sql)?,
        &price,
        row.get(2).map_err(sql)?,
        row.get(3).map_err(sql)?,
    )
    .map(Some)
}

fn insert(
    upsert: &mut Statement<'_>,
    pair: &str,
    rate: &ExchangeRateRecord,
) -> Result<(), StorageError> {
    upsert
        .execute(params![
            pair,
            rate.at_unix_seconds,
            rate.price.to_string(),
            granularity_code(rate.granularity),
            source_code(rate.source)
        ])
        .map_err(sql)?;
    Ok(())
}
