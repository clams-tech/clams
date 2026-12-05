#![doc = r" Calendar boundary snapshots in an explicit caller-selected timezone."]

use clams_ledger::{LocalDate, MidnightResolution, Timestamp, Zone};
use thiserror::Error;

#[doc = r" Calendar boundaries in a caller-selected reporting timezone."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarInterval {
    #[doc = r" Every local midnight."]
    Day,
    #[doc = r" Local midnight on Mondays."]
    Week,
    #[doc = r" Local midnight on the first of each month."]
    Month,
    #[doc = r" Local midnight on the first day of each calendar quarter (Jan, Apr, Jul, Oct)."]
    Quarter,
    #[doc = r" Local midnight on January 1 of each year."]
    Year,
}

impl CalendarInterval {
    #[doc = "Stable calendar interval name used in reports and exports."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Quarter => "quarter",
            Self::Year => "year",
        }
    }
}

#[doc = r" A bounded, strictly increasing set of explicit UTC balance cutoffs."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleSchedule {
    cutoffs: Vec<Timestamp>,
}

#[doc = r" Calendar selection failures never silently resolve an uncertain timezone offset."]
#[non_exhaustive]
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
    #[error("local midnight {local}T00:00:00 cannot be represented in UTC")]
    #[doc = r" A boundary and its offset exceed the UTC date range."]
    UtcOverflow {
        #[doc = r" Unresolvable local calendar date."]
        local: LocalDate,
    },
    #[error("local midnight {local}T00:00:00 does not exist in the reporting timezone")]
    #[doc = r" An interior calendar midnight falls within a timezone gap."]
    NonexistentMidnight {
        #[doc = r" Unresolvable local calendar date."]
        local: LocalDate,
    },
    #[error("local midnight {local}T00:00:00 is ambiguous in the reporting timezone")]
    #[doc = r" An interior calendar midnight maps to two UTC instants."]
    AmbiguousMidnight {
        #[doc = r" Unresolvable local calendar date."]
        local: LocalDate,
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
    pub fn try_new(
        start: Timestamp,
        end: Timestamp,
        timezone: &Zone,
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
        let local_start = timezone
            .checked_local_date(start)
            .ok_or(CalendarError::LocalDateTimeOverflow)?;
        let local_end = timezone
            .checked_local_date(end)
            .ok_or(CalendarError::LocalDateTimeOverflow)?;
        let mut date = local_start.0;
        loop {
            if date > local_end.0 {
                break;
            }
            if is_boundary(date, interval)
                && let Some(cutoff) = resolve(date, local_start, local_end, start, end, *timezone)?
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
            if date == local_end.0 {
                break;
            }
            date = date
                .checked_add_days(1)
                .ok_or(CalendarError::DateOverflow)?;
        }
        push(&mut cutoffs, end, max_samples)?;
        Ok(Self { cutoffs })
    }

    #[doc = r" Requested endpoints and interior UTC cutoffs, in strictly increasing order."]
    #[must_use]
    pub fn cutoffs(&self) -> &[Timestamp] {
        &self.cutoffs
    }

    #[doc = r" Transfers the validated cutoffs to a ledger history request."]
    #[must_use]
    pub fn into_cutoffs(self) -> Vec<Timestamp> {
        self.cutoffs
    }
}

fn is_boundary(date: LocalDate, interval: CalendarInterval) -> bool {
    match interval {
        CalendarInterval::Day => true,
        CalendarInterval::Week => date.is_monday(),
        CalendarInterval::Month => date.day() == 1,
        CalendarInterval::Quarter => date.day() == 1 && matches!(date.month(), 1 | 4 | 7 | 10),
        CalendarInterval::Year => date.day() == 1 && date.month() == 1,
    }
}

fn is_within_local(
    local: LocalDate,
    local_start: (LocalDate, bool),
    local_end: (LocalDate, bool),
) -> bool {
    (local > local_start.0) && (local < local_end.0 || (local == local_end.0 && !local_end.1))
}

fn is_outside_local(
    local: LocalDate,
    local_start: (LocalDate, bool),
    local_end: (LocalDate, bool),
) -> bool {
    local < local_start.0 || (local == local_start.0 && !local_start.1) || local > local_end.0
}

fn resolve(
    local: LocalDate,
    local_start: (LocalDate, bool),
    local_end: (LocalDate, bool),
    start: Timestamp,
    end: Timestamp,
    timezone: Zone,
) -> Result<Option<Timestamp>, CalendarError> {
    let interior = |utc| utc > start && utc < end;
    match timezone.resolve_midnight(local) {
        Some(MidnightResolution::Unique(utc)) => Ok(Some(utc).filter(|utc| interior(*utc))),
        Some(MidnightResolution::Ambiguous(first, second)) => {
            if interior(first) || interior(second) {
                Err(CalendarError::AmbiguousMidnight { local })
            } else {
                Ok(None)
            }
        }
        Some(MidnightResolution::Nonexistent) => {
            if is_within_local(local, local_start, local_end) {
                Err(CalendarError::NonexistentMidnight { local })
            } else {
                Ok(None)
            }
        }
        Some(_) => Err(CalendarError::UtcOverflow { local }),
        None => {
            if is_outside_local(local, local_start, local_end) {
                Ok(None)
            } else {
                Err(CalendarError::UtcOverflow { local })
            }
        }
    }
}

fn push(
    cutoffs: &mut Vec<Timestamp>,
    cutoff: Timestamp,
    limit: usize,
) -> Result<(), CalendarError> {
    if cutoffs.len() >= limit {
        return Err(CalendarError::SampleLimitExceeded { limit });
    }
    cutoffs.push(cutoff);
    Ok(())
}
