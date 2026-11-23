#![doc = r" Dense bucket indexing for single-scan balance history over contiguous journal keys."]

use std::collections::{HashMap, HashSet};

use clams_ledger::{DateTime, Utc};

use super::{Key, SqliteJournalRead, add, decode_posting_row, map_sql_error, movements};
use crate::api::StorageError;
use crate::api::journal::JournalMovement;

const MAX_DENSE_KEY: usize = 4_000_000;

enum BucketMap {
    Dense(Vec<u16>),
    Sparse(HashMap<i64, usize>),
}

impl BucketMap {
    fn new(max_key: i64, cutoffs: usize) -> Self {
        if let Ok(max_usize) = usize::try_from(max_key)
            && max_usize <= MAX_DENSE_KEY
            && cutoffs < usize::from(u16::MAX)
        {
            return Self::Dense(vec![u16::MAX; max_usize.saturating_add(1)]);
        }
        Self::Sparse(HashMap::new())
    }

    fn set(&mut self, key: i64, bucket: usize) {
        match self {
            Self::Dense(table) => {
                if let Ok(index) = usize::try_from(key)
                    && let Ok(value) = u16::try_from(bucket)
                    && let Some(slot) = table.get_mut(index)
                {
                    *slot = value;
                }
            }
            Self::Sparse(map) => {
                map.insert(key, bucket);
            }
        }
    }

    fn get(&self, key: i64) -> Option<usize> {
        match self {
            Self::Dense(table) => {
                let Ok(index) = usize::try_from(key) else {
                    return None;
                };
                let value = *table.get(index)?;
                (value != u16::MAX).then(|| usize::from(value))
            }
            Self::Sparse(map) => map.get(&key).copied(),
        }
    }
}

impl SqliteJournalRead<'_> {
    #[doc = r" Sums postings of non-excluded journals through the final cutoff into one bucket per cutoff"]
    #[doc = r" in a single sequential scan, applying live account overrides."]
    #[doc = r""]
    #[doc = r" Cutoffs must be strictly increasing. Bucket `k` holds journals with timestamp at or before"]
    #[doc = r" `cutoffs[k]` and after `cutoffs[k - 1]` (or from inception for `k == 0`)."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns corrupt posting data, overflow, or storage read failures."]
    pub fn window_buckets(
        &self,
        cutoffs: &[DateTime<Utc>],
    ) -> Result<Vec<Vec<JournalMovement>>, StorageError> {
        let Some(&last) = cutoffs.last() else {
            return Ok(Vec::new());
        };
        let excluded = self.excluded_journal_keys()?;
        let adjustments = self.adjusted_accounts()?;
        let map = self.journal_bucket_map(cutoffs, last, &excluded)?;
        let operation = "summing postings into history buckets";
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
        let mut buckets: Vec<HashMap<Key, i128>> =
            (0..cutoffs.len()).map(|_| HashMap::new()).collect();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let journal_key: i64 = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            let Some(bucket_idx) = map.get(journal_key) else {
                continue;
            };
            let Some(sums) = buckets.get_mut(bucket_idx) else {
                continue;
            };
            let (key, mantissa) = decode_posting_row(row, journal_key, &adjustments)?;
            add(sums, key, mantissa)?;
        }
        let instruments = self.instruments()?;
        buckets
            .into_iter()
            .map(|sums| movements(sums, &instruments))
            .collect()
    }

    fn journal_bucket_map(
        &self,
        cutoffs: &[DateTime<Utc>],
        last: DateTime<Utc>,
        excluded: &HashSet<i64>,
    ) -> Result<BucketMap, StorageError> {
        let operation = "indexing journal history buckets";
        let max_key: i64 = self
            .view
            .connection
            .query_row(
                "SELECT COALESCE(MAX(journal_key), 0) FROM journals",
                [],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error(operation, error))?;
        let mut map = BucketMap::new(max_key, cutoffs.len());
        let bounds: Vec<(i64, i64)> = cutoffs
            .iter()
            .map(|time| (time.timestamp(), i64::from(time.timestamp_subsec_nanos())))
            .collect();
        let mut statement = self
            .view
            .connection
            .prepare_cached(
                "SELECT journal_key, timestamp_seconds, timestamp_nanos FROM journals \
                 WHERE (timestamp_seconds, timestamp_nanos) <= (?1, ?2)",
            )
            .map_err(|error| map_sql_error(operation, error))?;
        let mut rows = statement
            .query(rusqlite::params![
                last.timestamp(),
                i64::from(last.timestamp_subsec_nanos())
            ])
            .map_err(|error| map_sql_error(operation, error))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error(operation, error))?
        {
            let key: i64 = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            if !excluded.is_empty() && excluded.contains(&key) {
                continue;
            }
            let ts = (
                row.get::<_, i64>(1)
                    .map_err(|error| map_sql_error(operation, error))?,
                row.get::<_, i64>(2)
                    .map_err(|error| map_sql_error(operation, error))?,
            );
            let idx = bounds.partition_point(|bound| *bound < ts);
            if idx < bounds.len() {
                map.set(key, idx);
            }
        }
        Ok(map)
    }
}
