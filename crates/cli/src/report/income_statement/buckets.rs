#![doc = "Computes half-open calendar buckets and timestamp membership for income statements."]

use clams_engine::{EngineRead, api::journal::JournalReadLimits};
use clams_ledger::{Timestamp, Zone};
use clams_reports::balance_history::SampleSchedule;

use crate::args::report::HistoryInterval;
use crate::report::history;
use crate::storage::CliResult;

pub(super) struct BucketPlan {
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub buckets: Vec<(Timestamp, Timestamp)>,
}

pub(super) fn compute(
    read: &EngineRead<'_>,
    interval: Option<HistoryInterval>,
    parsed_from: Option<Timestamp>,
    parsed_to: Option<Timestamp>,
    timezone: Zone,
) -> CliResult<BucketPlan> {
    let Some(interval) = interval else {
        return Ok(BucketPlan {
            from: parsed_from,
            to: parsed_to,
            buckets: Vec::new(),
        });
    };
    let Some(span) = read
        .journals(JournalReadLimits::default())?
        .activity_span()?
    else {
        return Ok(BucketPlan {
            from: parsed_from,
            to: parsed_to,
            buckets: Vec::new(),
        });
    };
    let start = parsed_from.unwrap_or(span.first);
    let end = parsed_to.unwrap_or(span.last);
    if start > end {
        return Err("--from must not be after --to".into());
    }
    let schedule = SampleSchedule::try_new(
        start,
        end,
        &timezone,
        interval.into(),
        history::MAX_HISTORY_SAMPLES,
    )?;
    let cutoffs = schedule.cutoffs();
    let end_exclusive = if parsed_to.is_some() {
        end
    } else {
        add_one_nano(end)?
    };
    let mut windows = Vec::new();
    if cutoffs.len() <= 1 {
        windows.push((start, end_exclusive));
    } else {
        for pair in cutoffs.windows(2) {
            if let [first, second] = pair {
                windows.push((*first, *second));
            }
        }
        if let Some(last) = windows.last_mut()
            && parsed_to.is_none()
        {
            last.1 = end_exclusive;
        }
    }
    Ok(BucketPlan {
        from: Some(start),
        to: Some(end_exclusive),
        buckets: windows,
    })
}

pub(super) fn index_of(buckets: &[(Timestamp, Timestamp)], ts: Timestamp) -> Option<usize> {
    if buckets.is_empty() {
        return None;
    }
    buckets
        .iter()
        .position(|(from, to)| ts >= *from && ts < *to)
}

fn add_one_nano(ts: Timestamp) -> CliResult<Timestamp> {
    let nanos = ts.timestamp_subsec_nanos();
    let (secs, next_nanos) = if nanos < 999_999_999 {
        (ts.timestamp(), nanos.saturating_add(1))
    } else {
        (
            ts.timestamp()
                .checked_add(1)
                .ok_or("timestamp upper bound overflow")?,
            0,
        )
    };
    Timestamp::from_timestamp(secs, next_nanos)
        .ok_or_else(|| "timestamp upper bound overflow".into())
}
