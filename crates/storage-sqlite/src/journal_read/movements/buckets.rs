#![doc = "Bucketed balance-history summation over strictly increasing cutoffs using `posting_daily_totals`."]

use std::collections::{BTreeSet, HashMap, HashSet};

use clams_ledger::Timestamp;
use rusqlite::params;

use super::rollups::{
    day_overflow, day_start_seconds, day_start_unchecked, decode_rollup_row_offset, negate,
};
use super::{
    Adjustments, Key, SqliteJournalRead, add, decode_posting_row, map_sql_error, movements,
};
use crate::api::StorageError;
use crate::api::journal::JournalMovement;
use crate::journal::rollups::{SECONDS_PER_DAY, day_utc};

const MAX_NANOS: i64 = 999_999_999;

impl SqliteJournalRead<'_> {
    #[doc = "Sums postings of non-excluded journals through the final cutoff into one bucket per cutoff,"]
    #[doc = "reading whole UTC days from `posting_daily_totals` and scanning only boundary days."]
    #[doc = ""]
    #[doc = "Cutoffs must be strictly increasing. Bucket `k` holds journals with timestamp at or before"]
    #[doc = "`cutoffs[k]` and after `cutoffs[k - 1]` (or from inception for `k == 0`)."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns corrupt posting data, overflow, or storage read failures."]
    pub fn window_buckets(
        &self,
        cutoffs: &[Timestamp],
    ) -> Result<Vec<Vec<JournalMovement>>, StorageError> {
        let Some(&last) = cutoffs.last() else {
            return Ok(Vec::new());
        };
        let excluded = self.excluded_journal_keys()?;
        let adjustments = self.adjusted_accounts()?;
        let bounds: Vec<(i64, i64)> = cutoffs
            .iter()
            .map(|time| (time.timestamp(), i64::from(time.timestamp_subsec_nanos())))
            .collect();
        let last_day = day_utc(last.timestamp());
        let boundary_days = self.partial_boundary_days(&bounds)?;
        let mut buckets: Vec<HashMap<Key, i128>> =
            (0..cutoffs.len()).map(|_| HashMap::new()).collect();
        self.bucket_whole_days(last_day, &boundary_days, &bounds, &mut buckets)?;
        self.apply_excluded_deltas(&excluded, &mut |day, key, neg| {
            if day <= last_day && !boundary_days.contains(&day) {
                let idx = bounds.partition_point(|bound| *bound < (day_start_unchecked(day), 1));
                if let Some(sums) = buckets.get_mut(idx) {
                    add(sums, key, neg)?;
                }
            }
            Ok(())
        })?;
        self.apply_adjustment_deltas(
            &excluded,
            &adjustments,
            &mut |day, old_key, new_key, amt| {
                if day <= last_day && !boundary_days.contains(&day) {
                    let idx =
                        bounds.partition_point(|bound| *bound < (day_start_unchecked(day), 1));
                    if let Some(sums) = buckets.get_mut(idx) {
                        let neg = negate(amt)?;
                        add(sums, old_key, neg)?;
                        add(sums, new_key, amt)?;
                    }
                }
                Ok(())
            },
        )?;
        let last_bound = (last.timestamp(), i64::from(last.timestamp_subsec_nanos()));
        for day in boundary_days {
            self.bucket_boundary_day(
                day,
                last_bound,
                &bounds,
                &excluded,
                &adjustments,
                &mut buckets,
            )?;
        }
        let instruments = self.instruments()?;
        buckets
            .into_iter()
            .map(|mut sums| {
                sums.retain(|_, value| *value != 0);
                movements(sums, &instruments)
            })
            .collect()
    }

    fn partial_boundary_days(&self, bounds: &[(i64, i64)]) -> Result<BTreeSet<i64>, StorageError> {
        let mut days = BTreeSet::new();
        for &(seconds, nanos) in bounds {
            let day = day_utc(seconds);
            if days.contains(&day) {
                continue;
            }
            let rem = seconds.rem_euclid(SECONDS_PER_DAY);
            let is_end = rem == SECONDS_PER_DAY - 1 && nanos == MAX_NANOS;
            let is_start = rem == 0 && nanos == 0;
            if is_end {
                continue;
            }
            if is_start && !self.has_journal_at(seconds, 0)? {
                continue;
            }
            days.insert(day);
        }
        Ok(days)
    }

    fn has_journal_at(&self, seconds: i64, nanos: i64) -> Result<bool, StorageError> {
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM journals WHERE timestamp_seconds=?1 AND timestamp_nanos=?2)",
            )
            .map_err(|error| map_sql_error("checking exact journal instant", error))?;
        statement
            .query_row(params![seconds, nanos], |row| row.get::<_, bool>(0))
            .map_err(|error| map_sql_error("checking exact journal instant", error))
    }

    fn bucket_whole_days(
        &self,
        last_day: i64,
        boundary_days: &BTreeSet<i64>,
        bounds: &[(i64, i64)],
        buckets: &mut [HashMap<Key, i128>],
    ) -> Result<(), StorageError> {
        let operation = "bucketing daily posting rollups";
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT day_utc,account_id,asset_id,instrument_key,side,precision,amount_mantissa \
                 FROM posting_daily_totals WHERE day_utc <= ?1",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = statement
            .query([last_day])
            .map_err(|error| map_sql_error(operation, error))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let day: i64 = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            if boundary_days.contains(&day) {
                continue;
            }
            let day_start = day_start_seconds(day)?;
            let idx = bounds.partition_point(|bound| *bound < (day_start, 1));
            let Some(sums) = buckets.get_mut(idx) else {
                continue;
            };
            let (key, mantissa) = decode_rollup_row_offset(row, 1)?;
            add(sums, key, mantissa)?;
        }
        Ok(())
    }

    fn bucket_boundary_day(
        &self,
        day: i64,
        last_bound: (i64, i64),
        bounds: &[(i64, i64)],
        excluded: &HashSet<i64>,
        adjustments: &Adjustments,
        buckets: &mut [HashMap<Key, i128>],
    ) -> Result<(), StorageError> {
        let operation = "bucketing boundary-day postings";
        let day_start = day_start_seconds(day)?;
        let next_start = day_start_seconds(day.checked_add(1).ok_or_else(day_overflow)?)?;
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT p.journal_key,p.line_key,p.account_id,p.asset_id,p.instrument_key,p.side,p.precision,p.amount_mantissa,j.timestamp_seconds,j.timestamp_nanos \
                 FROM journals j JOIN postings p ON p.journal_key=j.journal_key \
                 WHERE (j.timestamp_seconds,j.timestamp_nanos) >= (?1,0) \
                   AND (j.timestamp_seconds,j.timestamp_nanos) < (?2,0) \
                   AND (j.timestamp_seconds,j.timestamp_nanos) <= (?3,?4)",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = statement
            .query(params![day_start, next_start, last_bound.0, last_bound.1])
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
            let ts = (
                row.get::<_, i64>(8)
                    .map_err(|error| map_sql_error(operation, error))?,
                row.get::<_, i64>(9)
                    .map_err(|error| map_sql_error(operation, error))?,
            );
            let idx = bounds.partition_point(|bound| *bound < ts);
            let Some(sums) = buckets.get_mut(idx) else {
                continue;
            };
            let (key, mantissa) = decode_posting_row(row, journal_key, adjustments)?;
            add(sums, key, mantissa)?;
        }
        Ok(())
    }
}
