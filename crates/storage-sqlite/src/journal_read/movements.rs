#![doc = r" Exact posting movements and journal counts of a time window, summed in one scan without decoding journals."]

mod buckets;

use std::collections::{HashMap, HashSet, hash_map::Entry};

use clams_ledger::{Amount, Decimal, EntrySide, Instrument};
use rusqlite::{
    OptionalExtension, params_from_iter,
    types::{Value, ValueRef},
};

use super::{
    JournalWindowCounts, SqliteJournalRead, decode_account_id, decode_asset_id, map_sql_error,
};
use crate::api::StorageError;
use crate::api::journal::{JournalMovement, JournalWindow};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Key {
    account: [u8; 16],
    asset: [u8; 16],
    instrument: i64,
    credit: bool,
    precision: u8,
}

type Adjustments = HashMap<i64, Vec<(i64, [u8; 16])>>;

impl SqliteJournalRead<'_> {
    #[doc = r" Counts the journals of `window` and how many of them live metadata excludes."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns storage read failures or a count that does not fit."]
    pub fn window_counts(
        &self,
        window: &JournalWindow,
    ) -> Result<JournalWindowCounts, StorageError> {
        let (clause, values) = window_clause(window);
        let count = |sql: String, operation: &'static str| -> Result<u64, StorageError> {
            let total: i64 = self
                .view
                .connection
                .query_row(&sql, params_from_iter(values.iter()), |row| row.get(0))
                .map_err(|error| map_sql_error(operation, error))?;
            u64::try_from(total).map_err(|error| StorageError::backend(operation, error))
        };
        Ok(JournalWindowCounts {
            journals: count(
                format!("SELECT COUNT(*) FROM journals j WHERE {clause}"),
                "counting the journals of a window",
            )?,
            excluded: count(
                format!(
                    "SELECT COUNT(*) FROM main.event_metadata m CROSS JOIN journals j ON j.canonical_entity_id=m.event_id WHERE m.excluded=1 AND {clause}"
                ),
                "counting the excluded journals of a window",
            )?,
        })
    }

    #[doc = r" Sums the postings of the non-excluded journals of `window` by effective account, asset,"]
    #[doc = r" instrument, side and precision, applying live account overrides."]
    #[doc = r""]
    #[doc = r" One scan of the postings; memory scales with distinct keys, returned in stable order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns corrupt posting data, a sum outside the decimal range, or storage"]
    #[doc = r" read failures."]
    pub fn window_movements(
        &self,
        window: &JournalWindow,
    ) -> Result<Vec<JournalMovement>, StorageError> {
        let excluded = self.excluded_journal_keys()?;
        let adjustments = self.adjusted_accounts()?;
        if self.window_holds_every_journal(window)? {
            return self.scan_all_postings(&excluded, &adjustments);
        }
        if window.time_from.is_none() {
            let mut single = self.window_buckets(&[window.time_to])?;
            return Ok(single.pop().unwrap_or_default());
        }
        let (clause, values) = window_clause(window);
        let sql = format!(
            "SELECT p.journal_key,p.line_key,p.account_id,p.asset_id,p.instrument_key,p.side,p.precision,p.amount_mantissa \
             FROM journals j CROSS JOIN postings p ON p.journal_key=j.journal_key WHERE {clause}"
        );
        let operation = "summing the postings of a window";
        let mut statement = self
            .view
            .connection
            .prepare(&sql)
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = statement
            .query(params_from_iter(values.iter()))
            .map_err(|error| map_sql_error(operation, error))?;
        let mut sums = HashMap::<Key, i128>::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let journal_key: i64 = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            if excluded.contains(&journal_key) {
                continue;
            }
            let (key, mantissa) = decode_posting_row(row, journal_key, &adjustments)?;
            add(&mut sums, key, mantissa)?;
        }
        movements(sums, &self.instruments()?)
    }

    fn scan_all_postings(
        &self,
        excluded: &HashSet<i64>,
        adjustments: &Adjustments,
    ) -> Result<Vec<JournalMovement>, StorageError> {
        let operation = "summing the postings of a window";
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT p.journal_key,p.line_key,p.account_id,p.asset_id,p.instrument_key,p.side,p.precision,p.amount_mantissa FROM postings p",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = statement
            .query([])
            .map_err(|error| map_sql_error(operation, error))?;
        let mut sums = HashMap::<Key, i128>::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let journal_key: i64 = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            if !excluded.is_empty() && excluded.contains(&journal_key) {
                continue;
            }
            let (key, mantissa) = decode_posting_row(row, journal_key, adjustments)?;
            add(&mut sums, key, mantissa)?;
        }
        movements(sums, &self.instruments()?)
    }

    fn window_holds_every_journal(&self, window: &JournalWindow) -> Result<bool, StorageError> {
        let edge = |direction: &str| -> Result<Option<(i64, i64)>, StorageError> {
            self.view
                .connection
                .query_row(
                    &format!("SELECT timestamp_seconds,timestamp_nanos FROM journals ORDER BY timestamp_seconds {direction},timestamp_nanos {direction} LIMIT 1"),
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|error| map_sql_error("reading the journal time range", error))
        };
        let (Some(first), Some(last)) = (edge("ASC")?, edge("DESC")?) else {
            return Ok(true);
        };
        let bound = |time: clams_ledger::DateTime<clams_ledger::Utc>| {
            (time.timestamp(), i64::from(time.timestamp_subsec_nanos()))
        };
        Ok(bound(window.time_to) >= last
            && window.time_from.is_none_or(|from| bound(from) <= first))
    }

    fn excluded_journal_keys(&self) -> Result<HashSet<i64>, StorageError> {
        let operation = "listing the excluded journals";
        let mut statement = self
            .view
            .connection
            .prepare_cached("SELECT j.journal_key FROM main.event_metadata m CROSS JOIN journals j ON j.canonical_entity_id=m.event_id WHERE m.excluded=1")
            .map_err(|error| map_sql_error(operation, error))?;
        statement
            .query_map([], |row| row.get(0))
            .map_err(|error| map_sql_error(operation, error))?
            .collect::<Result<_, _>>()
            .map_err(|error| map_sql_error(operation, error))
    }

    fn adjusted_accounts(&self) -> Result<Adjustments, StorageError> {
        let operation = "listing the account overrides";
        let mut statement = self
            .view
            .connection
            .prepare(&format!(
                "WITH RECURSIVE {} SELECT j.journal_key,l.line_key,a.account_id FROM effective_adjustments a JOIN journals j ON j.journal_id=a.journal_id AND j.canonical_entity_id=a.event_id JOIN posting_lines l ON l.line_id=a.line_id",
                crate::read::transfer_links::adjustments_cte(
                    self.view.transfer_links()?,
                    self.view.custody_overlays()?
                )
            ))
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = statement
            .query([])
            .map_err(|error| map_sql_error(operation, error))?;
        let mut adjustments = Adjustments::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let journal_key: i64 = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            let line: i64 = row
                .get(1)
                .map_err(|error| map_sql_error(operation, error))?;
            let account = blob16(row.get_ref(2), "override account")?;
            adjustments
                .entry(journal_key)
                .or_default()
                .push((line, account));
        }
        Ok(adjustments)
    }
}

fn window_clause(window: &JournalWindow) -> (String, Vec<Value>) {
    let mut values = vec![
        Value::Integer(window.time_to.timestamp()),
        Value::Integer(i64::from(window.time_to.timestamp_subsec_nanos())),
    ];
    let mut clause = "(j.timestamp_seconds,j.timestamp_nanos)<=(?1,?2)".to_owned();
    if let Some(from) = window.time_from {
        values.push(Value::Integer(from.timestamp()));
        values.push(Value::Integer(i64::from(from.timestamp_subsec_nanos())));
        clause.push_str(" AND (j.timestamp_seconds,j.timestamp_nanos)>=(?3,?4)");
    }
    (clause, values)
}

fn decode_posting_row(
    row: &rusqlite::Row<'_>,
    journal_key: i64,
    adjustments: &Adjustments,
) -> Result<(Key, i128), StorageError> {
    let operation = "summing postings into history buckets";
    let mut account = blob16(row.get_ref(2), "posting account")?;
    if !adjustments.is_empty()
        && let Some(lines) = adjustments.get(&journal_key)
    {
        let line: i64 = row
            .get(1)
            .map_err(|error| map_sql_error(operation, error))?;
        if let Some((_, adjusted)) = lines.iter().find(|(id, _)| *id == line) {
            account = *adjusted;
        }
    }
    let side: i64 = row
        .get(5)
        .map_err(|error| map_sql_error(operation, error))?;
    let precision: i64 = row
        .get(6)
        .map_err(|error| map_sql_error(operation, error))?;
    let key = Key {
        account,
        asset: blob16(row.get_ref(3), "posting asset")?,
        instrument: row
            .get(4)
            .map_err(|error| map_sql_error(operation, error))?,
        credit: side == 1,
        precision: u8::try_from(precision).map_err(|error| {
            StorageError::Corruption(format!("posting precision is invalid: {error}"))
        })?,
    };
    let mantissa = i128::from_be_bytes(blob16(row.get_ref(7), "posting amount")?);
    Ok((key, mantissa))
}

fn blob16(value: rusqlite::Result<ValueRef<'_>>, field: &str) -> Result<[u8; 16], StorageError> {
    let bytes = value
        .and_then(|value| value.as_blob().map_err(Into::into))
        .map_err(|error| map_sql_error("reading a posting column", error))?;
    <[u8; 16]>::try_from(bytes).map_err(|error| {
        StorageError::Corruption(format!("{field} must be exactly 16 bytes: {error}"))
    })
}

fn add(sums: &mut HashMap<Key, i128>, key: Key, mantissa: i128) -> Result<(), StorageError> {
    match sums.entry(key) {
        Entry::Occupied(entry) => {
            let sum = entry.into_mut();
            *sum = sum.checked_add(mantissa).ok_or_else(|| {
                StorageError::Corruption("summed posting amounts overflow 128 bits".to_owned())
            })?;
        }
        Entry::Vacant(entry) => {
            entry.insert(mantissa);
        }
    }
    Ok(())
}

fn movements(
    sums: HashMap<Key, i128>,
    instruments: &HashMap<i64, Instrument>,
) -> Result<Vec<JournalMovement>, StorageError> {
    let mut sums: Vec<_> = sums.into_iter().collect();
    sums.sort_unstable_by_key(|(key, _)| *key);
    sums.into_iter()
        .map(|(key, mantissa)| {
            let amount = Decimal::try_from_i128_with_scale(mantissa, u32::from(key.precision))
                .map_err(|error| error.to_string())
                .and_then(|value| {
                    Amount::new(value, key.precision).map_err(|error| error.to_string())
                })
                .map_err(|error| {
                    StorageError::Corruption(format!("summed posting amount is invalid: {error}"))
                })?;
            Ok(JournalMovement {
                account_id: decode_account_id(&key.account)?,
                asset_id: decode_asset_id(&key.asset)?,
                instrument: *instruments.get(&key.instrument).ok_or_else(|| {
                    StorageError::Corruption(format!(
                        "posting instrument {} is not stored",
                        key.instrument
                    ))
                })?,
                side: if key.credit {
                    EntrySide::Credit
                } else {
                    EntrySide::Debit
                },
                amount,
            })
        })
        .collect()
}
