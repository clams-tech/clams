#![doc = "Distinct cached rate pairs and ordered pages of observed prices."]

use crate::{
    SqliteReadView,
    api::{
        Page, StorageError,
        rates::{ExchangeRateRecord, validate_rate_pair},
    },
    read::fetch_limit,
};
use rusqlite::params;
use std::{num::NonZeroU32, ops::Range};

use super::codec::{decode_rate, sql};

fn pair(row: &rusqlite::Row<'_>) -> Result<String, StorageError> {
    let value: String = row.get(0).map_err(sql)?;
    validate_rate_pair(&value)?;
    Ok(value)
}

fn rate(row: &rusqlite::Row<'_>) -> Result<ExchangeRateRecord, StorageError> {
    let source: String = row.get(3).map_err(sql)?;
    decode_rate(
        row.get(0).map_err(sql)?,
        &row.get::<_, String>(1).map_err(sql)?,
        row.get(2).map_err(sql)?,
        &source,
    )
}

impl SqliteReadView {
    #[doc = "Lists every distinct cached pair in lexical order."]
    #[doc = "# Errors"]
    #[doc = "Returns malformed stored pairs, unreadable rows or backend errors."]
    pub fn rate_pairs(&self) -> Result<Vec<String>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT DISTINCT pair FROM exchange_rates ORDER BY pair")
            .map_err(sql)?;
        let mut rows = statement.query([]).map_err(sql)?;
        let mut pairs = Vec::new();
        while let Some(row) = rows.next().map_err(sql)? {
            pairs.push(pair(row)?);
        }
        Ok(pairs)
    }

    #[doc = "Reads cached rates in ascending time order in a half-open Unix-seconds range, after an exclusive continuation hour."]
    #[doc = "The result count supplies the page size, with lookahead for its continuation."]
    #[doc = "# Errors"]
    #[doc = "Rejects malformed pairs, reversed ranges, out-of-range cursors and unreadable rows."]
    pub fn rate_range(
        &self,
        pair: &str,
        range: Range<i64>,
        after: Option<i64>,
        limit: NonZeroU32,
    ) -> Result<Page<ExchangeRateRecord, i64>, StorageError> {
        validate_rate_pair(pair)?;
        if range.start > range.end || after.is_some_and(|at| !range.contains(&at)) {
            return Err(StorageError::InvalidInput(
                "rate range is reversed or its cursor is outside the range".to_owned(),
            ));
        }
        let maximum = usize::try_from(limit.get()).map_err(StorageError::invalid_because(
            "rate page size is not representable",
        ))?;
        let mut statement = self.connection.prepare_cached("SELECT at_seconds, price, granularity, source FROM exchange_rates WHERE pair = ?1 AND at_seconds >= ?2 AND at_seconds < ?3 AND (?4 IS NULL OR at_seconds > ?4) ORDER BY at_seconds LIMIT ?5").map_err(sql)?;
        let mut rows = statement
            .query(params![
                pair,
                range.start,
                range.end,
                after,
                fetch_limit(limit.get())
            ])
            .map_err(sql)?;
        let mut items: Vec<ExchangeRateRecord> = Vec::new();
        while let Some(row) = rows.next().map_err(sql)? {
            if items.len() == maximum {
                let next = items.last().map(|item| item.at_unix_seconds);
                return Ok(Page { items, next });
            }
            items.push(rate(row)?);
        }
        Ok(Page { items, next: None })
    }
}
