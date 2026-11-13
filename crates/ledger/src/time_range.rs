#![doc = r" Half-open UTC timestamp ranges used by inventory, reports, and processing."]

use chrono::{DateTime, Utc};
use thiserror::Error;

fn bound_label(bound: Option<&DateTime<Utc>>) -> String {
    bound.map_or_else(|| "unbounded".to_owned(), DateTime::to_rfc3339)
}

#[doc = r" An optional half-open UTC timestamp range."]
#[doc = r""]
#[doc = r" The start is inclusive and the end is exclusive. An equal start and end is"]
#[doc = r" a valid empty range. Missing bounds extend indefinitely in that direction."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeRange {
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
}

#[doc = r" Invalid timestamp range bounds."]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TimeRangeError {
    #[doc = r" The lower bound is later than the upper bound."]
    #[error("time range start {} is later than end {}", bound_label(.start.as_ref()), bound_label(.end.as_ref()))]
    InvalidRange {
        #[doc = r" Requested inclusive lower bound."]
        start: Option<DateTime<Utc>>,
        #[doc = r" Requested exclusive upper bound."]
        end: Option<DateTime<Utc>>,
    },
}

impl TimeRange {
    #[doc = r" Validates a half-open UTC timestamp range."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`TimeRangeError::InvalidRange`] when `start` is later than `end`."]
    pub fn try_new(
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
    ) -> Result<Self, TimeRangeError> {
        if matches!((start, end), (Some(start), Some(end)) if start > end) {
            return Err(TimeRangeError::InvalidRange { start, end });
        }
        Ok(Self { start, end })
    }

    #[doc = r" Returns an unbounded range containing every timestamp."]
    #[must_use]
    pub const fn all() -> Self {
        Self {
            start: None,
            end: None,
        }
    }

    #[doc = r" Returns the inclusive lower bound, if one was supplied."]
    #[must_use]
    pub const fn start(self) -> Option<DateTime<Utc>> {
        self.start
    }

    #[doc = r" Returns the exclusive upper bound, if one was supplied."]
    #[must_use]
    pub const fn end(self) -> Option<DateTime<Utc>> {
        self.end
    }

    #[doc = r" Reports whether `timestamp` lies within this half-open range."]
    #[must_use]
    pub fn contains(self, timestamp: DateTime<Utc>) -> bool {
        self.start.is_none_or(|start| timestamp >= start)
            && self.end.is_none_or(|end| timestamp < end)
    }
}
