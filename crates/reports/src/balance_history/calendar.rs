#![doc = r" Calendar boundary snapshots in an explicit caller-selected timezone."]

use chrono::{
    DateTime, Datelike, Days, LocalResult, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc,
};
use thiserror::Error;

#[doc = r" Calendar boundaries in a caller-selected reporting timezone."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarInterval {
    #[doc = r" Every local midnight."]
    Day,
    #[doc = r" Local midnight on Mondays."]
    Week,
    #[doc = r" Local midnight on the first of each month."]
    Month,
}

impl CalendarInterval {
    #[doc = "Stable calendar interval name used in reports and exports."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
}

#[doc = r" A bounded, strictly increasing set of explicit UTC balance cutoffs."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleSchedule {
    cutoffs: Vec<DateTime<Utc>>,
}

#[doc = r" Calendar selection failures never silently resolve an uncertain timezone offset."]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CalendarError {
    #[error("calendar sample count overflowed")]
    #[doc = "The number of calendar samples exceeds the platform range."]
    CountOverflow,
    #[error("calendar range starts after its end")]
    #[doc = r" The requested start is later than the end."]
    ReversedRange,
    #[error("calendar schedule exceeds the sample limit of {limit}")]
    #[doc = r" Requested endpoints and boundaries exceed the caller's output bound."]
    SampleLimitExceeded {
        #[doc = r" Maximum permitted number of samples, including endpoints."]
        limit: usize,
    },
    #[error("calendar date arithmetic overflow")]
    #[doc = r" The next calendar date is outside the supported range."]
    DateOverflow,
    #[error("UTC endpoint cannot be represented in the reporting timezone")]
    #[doc = r" An endpoint and its timezone offset exceed the local date range."]
    LocalDateTimeOverflow,
    #[error("local midnight {local} cannot be represented in UTC")]
    #[doc = r" A boundary and its offset exceed the UTC date range."]
    UtcOverflow {
        #[doc = r" Unresolvable local calendar midnight."]
        local: NaiveDateTime,
    },
    #[error("local midnight {local} does not exist in the reporting timezone")]
    #[doc = r" An interior calendar midnight falls within a timezone gap."]
    NonexistentMidnight {
        #[doc = r" Unresolvable local calendar midnight."]
        local: NaiveDateTime,
    },
    #[error("local midnight {local} is ambiguous in the reporting timezone")]
    #[doc = r" An interior calendar midnight maps to two UTC instants."]
    AmbiguousMidnight {
        #[doc = r" Unresolvable local calendar midnight."]
        local: NaiveDateTime,
    },
    #[error("reporting timezone produced non-increasing calendar boundaries")]
    #[doc = r" A timezone mapping did not preserve strict UTC boundary order."]
    NonIncreasingBoundary,
}

impl SampleSchedule {
    #[doc = r" Includes exact start/end instants once and interior local calendar midnights."]
    #[doc = r" Weeks begin Monday. Calendar dates advance independently of elapsed hours."]
    #[doc = r" An equal range produces one cutoff, including with a one-sample limit."]
    #[doc = r" No clock, environment timezone, or balance snapshot affects this selection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for reversed ranges, insufficient sample capacity,"]
    #[doc = r" unrepresentable dates, or nonexistent/ambiguous interior midnights."]
    pub fn try_new<Tz: TimeZone>(
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        timezone: &Tz,
        interval: CalendarInterval,
        max_samples: usize,
    ) -> Result<Self, CalendarError> {
        if start > end {
            return Err(CalendarError::ReversedRange);
        }
        let mut cutoffs = Vec::new();
        push(&mut cutoffs, start, max_samples)?;
        if start == end {
            return Ok(Self { cutoffs });
        }
        if max_samples < 2 {
            return Err(CalendarError::SampleLimitExceeded { limit: max_samples });
        }
        let local_start = local_endpoint(start, timezone)?;
        let local_end = local_endpoint(end, timezone)?;
        let mut date = local_start.date();
        loop {
            if date > local_end.date() {
                break;
            }
            if is_boundary(date, interval) {
                let local = date
                    .and_hms_opt(0, 0, 0)
                    .ok_or(CalendarError::DateOverflow)?;
                if let Some(cutoff) = resolve(local, local_start, local_end, start, end, timezone)?
                {
                    if cutoffs.last().is_some_and(|previous| *previous >= cutoff) {
                        return Err(CalendarError::NonIncreasingBoundary);
                    }

                    if cutoffs
                        .len()
                        .checked_add(1)
                        .ok_or(CalendarError::CountOverflow)?
                        >= max_samples
                    {
                        return Err(CalendarError::SampleLimitExceeded { limit: max_samples });
                    }
                    push(&mut cutoffs, cutoff, max_samples)?;
                }
            }
            if date == local_end.date() {
                break;
            }
            date = date
                .checked_add_days(Days::new(1))
                .ok_or(CalendarError::DateOverflow)?;
        }
        push(&mut cutoffs, end, max_samples)?;
        Ok(Self { cutoffs })
    }

    #[doc = r" Requested endpoints and interior UTC cutoffs, in strictly increasing order."]
    #[must_use]
    pub fn cutoffs(&self) -> &[DateTime<Utc>] {
        &self.cutoffs
    }

    #[doc = r" Transfers the validated cutoffs to a ledger history request."]
    #[must_use]
    pub fn into_cutoffs(self) -> Vec<DateTime<Utc>> {
        self.cutoffs
    }
}

fn local_endpoint<Tz: TimeZone>(
    instant: DateTime<Utc>,
    timezone: &Tz,
) -> Result<NaiveDateTime, CalendarError> {
    instant
        .naive_utc()
        .checked_add_offset(
            timezone
                .offset_from_utc_datetime(&instant.naive_utc())
                .fix(),
        )
        .ok_or(CalendarError::LocalDateTimeOverflow)
}

fn is_boundary(date: NaiveDate, interval: CalendarInterval) -> bool {
    match interval {
        CalendarInterval::Day => true,
        CalendarInterval::Week => date.weekday() == chrono::Weekday::Mon,
        CalendarInterval::Month => date.day() == 1,
    }
}

fn resolve<Tz: TimeZone>(
    local: NaiveDateTime,
    local_start: NaiveDateTime,
    local_end: NaiveDateTime,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    timezone: &Tz,
) -> Result<Option<DateTime<Utc>>, CalendarError> {
    let to_utc = |offset: Tz::Offset| {
        local
            .checked_sub_offset(offset.fix())
            .map(|utc| utc.and_utc())
            .ok_or(CalendarError::UtcOverflow { local })
    };
    let interior = |utc| utc > start && utc < end;
    match timezone.offset_from_local_datetime(&local) {
        LocalResult::Single(offset) => match to_utc(offset) {
            Ok(utc) => Ok(Some(utc).filter(|utc| interior(*utc))),
            Err(error) => {
                if local < local_start || local > local_end {
                    Ok(None)
                } else {
                    Err(error)
                }
            }
        },
        LocalResult::Ambiguous(first, second) => {
            if interior(to_utc(first)?) || interior(to_utc(second)?) {
                Err(CalendarError::AmbiguousMidnight { local })
            } else {
                Ok(None)
            }
        }
        LocalResult::None => {
            if local > local_start && local < local_end {
                Err(CalendarError::NonexistentMidnight { local })
            } else {
                Ok(None)
            }
        }
    }
}

fn push(
    cutoffs: &mut Vec<DateTime<Utc>>,
    cutoff: DateTime<Utc>,
    limit: usize,
) -> Result<(), CalendarError> {
    if cutoffs.len() >= limit {
        return Err(CalendarError::SampleLimitExceeded { limit });
    }
    cutoffs.push(cutoff);
    Ok(())
}
