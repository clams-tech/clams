#![doc = r" Exchange rate lookups and coverage reads."]

use crate::api::StorageError;
use crate::api::rates::{ExchangeRateRecord, RateCoverageRecord, validate_rate_pair};
use rusqlite::{Connection, OptionalExtension, params};

use super::codec::{decode_rate, sql};
use crate::{SqliteReadView, SqliteStorage};

fn coverage(connection: &Connection, pair: &str) -> Result<RateCoverageRecord, StorageError> {
    validate_rate_pair(pair)?;
    let archive: Option<(i64, Option<String>)> = connection
        .query_row(
            "SELECT archive_through, etag FROM exchange_rate_archives WHERE pair = ?1",
            [pair],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    let latest: Option<i64> = connection
        .query_row(
            "SELECT max(at_seconds) FROM exchange_rates WHERE pair = ?1",
            [pair],
            |row| row.get(0),
        )
        .map_err(sql)?;
    Ok(RateCoverageRecord {
        pair: pair.to_owned(),
        archive_through: archive.as_ref().map(|(through, _)| *through),
        archive_etag: archive.and_then(|(_, etag)| etag),
        latest,
    })
}

fn at_or_before(
    connection: &Connection,
    pair: &str,
    at_unix_seconds: i64,
) -> Result<Option<ExchangeRateRecord>, StorageError> {
    validate_rate_pair(pair)?;
    let row: Option<(i64, String, i64, String)> = connection
        .query_row(
            "SELECT at_seconds, price, granularity, source FROM exchange_rates
             WHERE pair = ?1 AND at_seconds <= ?2 ORDER BY at_seconds DESC LIMIT 1",
            params![pair, at_unix_seconds],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(sql)?;
    row.map(|(at, price, granularity, source)| decode_rate(at, &price, granularity, &source))
        .transpose()
}

impl SqliteReadView {
    #[doc = r" Coverage held for `pair`: the end of the stored bulk archive and the newest stored rate."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a malformed pair and reports corrupt or unreadable stored rows."]
    pub fn rate_coverage(&self, pair: &str) -> Result<RateCoverageRecord, StorageError> {
        coverage(&self.connection, pair)
    }

    #[doc = r" The newest stored rate whose timestamp is at or before `at_unix_seconds`, if any."]
    #[doc = r""]
    #[doc = r" A rate after `at_unix_seconds` is never returned. The caller classifies staleness."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a malformed pair and reports corrupt or unreadable stored rows."]
    pub fn rate_at_or_before(
        &self,
        pair: &str,
        at_unix_seconds: i64,
    ) -> Result<Option<ExchangeRateRecord>, StorageError> {
        at_or_before(&self.connection, pair, at_unix_seconds)
    }
}

impl SqliteStorage {
    #[doc = r" Coverage held for `pair`: the end of the stored bulk archive and the newest stored rate."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a malformed pair and reports corrupt or unreadable stored rows."]
    pub fn rate_coverage(&self, pair: &str) -> Result<RateCoverageRecord, StorageError> {
        coverage(&self.connection, pair)
    }

    #[doc = r" The newest stored rate whose timestamp is at or before `at_unix_seconds`, if any."]
    #[doc = r""]
    #[doc = r" A rate after `at_unix_seconds` is never returned. The caller classifies staleness."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a malformed pair and reports corrupt or unreadable stored rows."]
    pub fn rate_at_or_before(
        &self,
        pair: &str,
        at_unix_seconds: i64,
    ) -> Result<Option<ExchangeRateRecord>, StorageError> {
        at_or_before(&self.connection, pair, at_unix_seconds)
    }
}
