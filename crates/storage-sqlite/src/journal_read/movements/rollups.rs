#![doc = "Fast balance-sheet aggregation and live exclusion/override deltas over `posting_daily_totals`."]

use std::collections::{HashMap, HashSet};

use rusqlite::params;

use super::{
    Adjustments, Key, SqliteJournalRead, add, blob16, decode_posting_row, map_sql_error, movements,
};
use crate::api::StorageError;
use crate::api::journal::{JournalMovement, JournalWindow};
use crate::journal::rollups::{SECONDS_PER_DAY, day_utc};

impl SqliteJournalRead<'_> {
    #[doc = "Sums every non-excluded posting from `posting_daily_totals`, applying live exclusions and overrides."]
    pub(super) fn rollup_all_postings(
        &self,
        excluded: &HashSet<i64>,
        adjustments: &Adjustments,
    ) -> Result<Vec<JournalMovement>, StorageError> {
        let mut sums = HashMap::<Key, i128>::new();
        self.sum_daily_rollups(None, None, &mut sums)?;
        self.apply_excluded_deltas(excluded, &mut |_day, key, neg| add(&mut sums, key, neg))?;
        self.apply_adjustment_deltas(excluded, adjustments, &mut |_day, old_key, new_key, amt| {
            let neg = negate(amt)?;
            add(&mut sums, old_key, neg)?;
            add(&mut sums, new_key, amt)
        })?;
        sums.retain(|_, value| *value != 0);
        movements(sums, &self.instruments()?)
    }

    #[doc = "Sums postings inside a bounded `window` using `posting_daily_totals` for interior UTC days"]
    #[doc = "and `journals_chronology` scans only for the partial boundary day(s)."]
    pub(super) fn rollup_window(
        &self,
        window: &JournalWindow,
        excluded: &HashSet<i64>,
        adjustments: &Adjustments,
    ) -> Result<Vec<JournalMovement>, StorageError> {
        let end_day = day_utc(window.time_to.timestamp());
        let mut sums = HashMap::<Key, i128>::new();
        let (min_whole, max_whole_excl) = match window.time_from {
            None => (None, Some(end_day)),
            Some(from) => {
                let start_day = day_utc(from.timestamp());
                let Some(next_day) = start_day.checked_add(1) else {
                    return self.scan_window_direct(window, excluded, adjustments);
                };
                if next_day >= end_day {
                    return self.scan_window_direct(window, excluded, adjustments);
                }
                (Some(next_day), Some(end_day))
            }
        };
        self.sum_daily_rollups(min_whole, max_whole_excl, &mut sums)?;
        let in_whole = |day: i64| {
            min_whole.is_none_or(|min| day >= min) && max_whole_excl.is_none_or(|max| day < max)
        };
        self.apply_excluded_deltas(excluded, &mut |day, key, neg| {
            if in_whole(day) {
                add(&mut sums, key, neg)?;
            }
            Ok(())
        })?;
        self.apply_adjustment_deltas(excluded, adjustments, &mut |day, old_key, new_key, amt| {
            if in_whole(day) {
                let neg = negate(amt)?;
                add(&mut sums, old_key, neg)?;
                add(&mut sums, new_key, amt)?;
            }
            Ok(())
        })?;
        if let Some(from) = window.time_from {
            let start_day = day_utc(from.timestamp());
            let next_start = day_start_seconds(start_day.checked_add(1).ok_or_else(day_overflow)?)?;
            self.scan_time_range(
                (from.timestamp(), i64::from(from.timestamp_subsec_nanos())),
                (next_start, 0),
                false,
                excluded,
                adjustments,
                &mut sums,
            )?;
        }
        let end_start = day_start_seconds(end_day)?;
        self.scan_time_range(
            (end_start, 0),
            (
                window.time_to.timestamp(),
                i64::from(window.time_to.timestamp_subsec_nanos()),
            ),
            true,
            excluded,
            adjustments,
            &mut sums,
        )?;
        sums.retain(|_, value| *value != 0);
        movements(sums, &self.instruments()?)
    }

    fn sum_daily_rollups(
        &self,
        min_day_inclusive: Option<i64>,
        max_day_exclusive: Option<i64>,
        sums: &mut HashMap<Key, i128>,
    ) -> Result<(), StorageError> {
        let operation = "reading daily posting rollups";
        let (sql, lower, upper) = match (min_day_inclusive, max_day_exclusive) {
            (None, None) => (
                "SELECT account_id,asset_id,instrument_key,side,precision,amount_mantissa FROM posting_daily_totals",
                None,
                None,
            ),
            (None, Some(max)) => (
                "SELECT account_id,asset_id,instrument_key,side,precision,amount_mantissa FROM posting_daily_totals WHERE day_utc < ?1",
                Some(max),
                None,
            ),
            (Some(min), Some(max)) => (
                "SELECT account_id,asset_id,instrument_key,side,precision,amount_mantissa FROM posting_daily_totals WHERE day_utc >= ?1 AND day_utc < ?2",
                Some(min),
                Some(max),
            ),
            (Some(min), None) => (
                "SELECT account_id,asset_id,instrument_key,side,precision,amount_mantissa FROM posting_daily_totals WHERE day_utc >= ?1",
                Some(min),
                None,
            ),
        };
        let mut statement = self
            .view
            .connection
            .prepare_cached(sql)
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = match (lower, upper) {
            (None, None) => statement.query([]),
            (Some(a), None) => statement.query([a]),
            (Some(a), Some(b)) => statement.query(params![a, b]),
            (None, Some(b)) => statement.query([b]),
        }
        .map_err(|error| map_sql_error(operation, error))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let (key, mantissa) = decode_rollup_row_offset(row, 0)?;
            add(sums, key, mantissa)?;
        }
        Ok(())
    }

    fn scan_time_range(
        &self,
        from_inclusive: (i64, i64),
        to_bound: (i64, i64),
        to_inclusive: bool,
        excluded: &HashSet<i64>,
        adjustments: &Adjustments,
        sums: &mut HashMap<Key, i128>,
    ) -> Result<(), StorageError> {
        let operation = "scanning boundary-day postings";
        let sql = if to_inclusive {
            "SELECT p.journal_key,p.line_key,p.account_id,p.asset_id,p.instrument_key,p.side,p.precision,p.amount_mantissa \
             FROM journals j JOIN postings p ON p.journal_key=j.journal_key \
             WHERE (j.timestamp_seconds,j.timestamp_nanos) >= (?1,?2) \
               AND (j.timestamp_seconds,j.timestamp_nanos) <= (?3,?4)"
        } else {
            "SELECT p.journal_key,p.line_key,p.account_id,p.asset_id,p.instrument_key,p.side,p.precision,p.amount_mantissa \
             FROM journals j JOIN postings p ON p.journal_key=j.journal_key \
             WHERE (j.timestamp_seconds,j.timestamp_nanos) >= (?1,?2) \
               AND (j.timestamp_seconds,j.timestamp_nanos) < (?3,?4)"
        };
        let mut statement = self
            .view
            .connection
            .prepare_cached(sql)
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = statement
            .query(params![
                from_inclusive.0,
                from_inclusive.1,
                to_bound.0,
                to_bound.1
            ])
            .map_err(|error| map_sql_error(operation, error))?;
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
            add(sums, key, mantissa)?;
        }
        Ok(())
    }

    pub(super) fn apply_excluded_deltas(
        &self,
        excluded: &HashSet<i64>,
        on_row: &mut impl FnMut(i64, Key, i128) -> Result<(), StorageError>,
    ) -> Result<(), StorageError> {
        if excluded.is_empty() {
            return Ok(());
        }
        let operation = "subtracting excluded journal postings from rollups";
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT j.timestamp_seconds,p.account_id,p.asset_id,p.instrument_key,p.side,p.precision,p.amount_mantissa \
                 FROM journals j JOIN postings p ON p.journal_key=j.journal_key WHERE j.journal_key=?1",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        for &journal_key in excluded {
            let mut rows = statement
                .query([journal_key])
                .map_err(|error| map_sql_error(operation, error))?;
            while let Some(row) = rows
                .next()
                .map_err(|error| map_sql_error(operation, error))?
            {
                let ts: i64 = row
                    .get(0)
                    .map_err(|error| map_sql_error(operation, error))?;
                let (key, mantissa) = decode_rollup_row_offset(row, 1)?;
                on_row(day_utc(ts), key, negate(mantissa)?)?;
            }
        }
        Ok(())
    }

    pub(super) fn apply_adjustment_deltas(
        &self,
        excluded: &HashSet<i64>,
        adjustments: &Adjustments,
        on_row: &mut impl FnMut(i64, Key, Key, i128) -> Result<(), StorageError>,
    ) -> Result<(), StorageError> {
        if adjustments.is_empty() {
            return Ok(());
        }
        let operation = "applying account overrides to rollups";
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT j.timestamp_seconds,p.account_id,p.asset_id,p.instrument_key,p.side,p.precision,p.amount_mantissa \
                 FROM journals j JOIN postings p ON p.journal_key=j.journal_key \
                 WHERE j.journal_key=?1 AND p.line_key=?2",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        for (&journal_key, lines) in adjustments {
            if excluded.contains(&journal_key) {
                continue;
            }
            for &(line_key, new_account) in lines {
                let mut rows = statement
                    .query(params![journal_key, line_key])
                    .map_err(|error| map_sql_error(operation, error))?;
                while let Some(row) = rows
                    .next()
                    .map_err(|error| map_sql_error(operation, error))?
                {
                    let ts: i64 = row
                        .get(0)
                        .map_err(|error| map_sql_error(operation, error))?;
                    let (old_key, mantissa) = decode_rollup_row_offset(row, 1)?;
                    if old_key.account == new_account {
                        continue;
                    }
                    let new_key = Key {
                        account: new_account,
                        ..old_key
                    };
                    on_row(day_utc(ts), old_key, new_key, mantissa)?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn decode_rollup_row_offset(
    row: &rusqlite::Row<'_>,
    offset: usize,
) -> Result<(Key, i128), StorageError> {
    let operation = "reading daily posting rollup row";
    let account = blob16(row.get_ref(offset), "rollup account")?;
    let asset = blob16(row.get_ref(offset.saturating_add(1)), "rollup asset")?;
    let instrument: i64 = row
        .get(offset.saturating_add(2))
        .map_err(|error| map_sql_error(operation, error))?;
    let side: i64 = row
        .get(offset.saturating_add(3))
        .map_err(|error| map_sql_error(operation, error))?;
    let precision: i64 = row
        .get(offset.saturating_add(4))
        .map_err(|error| map_sql_error(operation, error))?;
    let mantissa = i128::from_be_bytes(blob16(
        row.get_ref(offset.saturating_add(5)),
        "rollup amount",
    )?);
    let key = Key {
        account,
        asset,
        instrument,
        credit: side == 1,
        precision: u8::try_from(precision).map_err(|error| {
            StorageError::Corruption(format!("rollup precision is invalid: {error}"))
        })?,
    };
    Ok((key, mantissa))
}

pub(super) fn negate(amount: i128) -> Result<i128, StorageError> {
    amount.checked_neg().ok_or_else(|| {
        StorageError::Corruption("negated posting amount overflows 128 bits".to_owned())
    })
}

pub(super) fn day_start_seconds(day: i64) -> Result<i64, StorageError> {
    day.checked_mul(SECONDS_PER_DAY).ok_or_else(day_overflow)
}

pub(super) fn day_start_unchecked(day: i64) -> i64 {
    day.saturating_mul(SECONDS_PER_DAY)
}

pub(super) fn day_overflow() -> StorageError {
    StorageError::Corruption("daily rollup day index overflows 64-bit seconds".to_owned())
}
