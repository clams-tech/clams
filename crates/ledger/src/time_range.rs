#![doc = "Half-open UTC timestamp ranges used by inventory, reports, and processing."]

use thiserror::Error;

use crate::Timestamp;

fn bound_label(bound: Option<&Timestamp>) -> String {
    bound.map_or_else(|| "unbounded".to_owned(), |value| value.to_rfc3339())
}

#[doc = "An optional half-open UTC timestamp range."]
#[doc = ""]
#[doc = "The start is inclusive and the end is exclusive. An equal start and end is"]
#[doc = "a valid empty range. Missing bounds extend indefinitely in that direction."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeRange {
    start: Option<Timestamp>,
    end: Option<Timestamp>,
}

#[doc = "Invalid timestamp range bounds."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TimeRangeError {
    #[doc = "The lower bound is later than the upper bound."]
    #[error("time range start {} is later than end {}", bound_label(.start.as_ref()), bound_label(.end.as_ref()))]
    InvalidRange {
        #[doc = "Requested inclusive lower bound."]
        start: Option<Timestamp>,
        #[doc = "Requested exclusive upper bound."]
        end: Option<Timestamp>,
    },
}

impl TimeRange {
    #[doc = "Validates a half-open UTC timestamp range."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = ""]
    #[doc = "Returns [`TimeRangeError::InvalidRange`] when `start` is later than `end`."]
    pub fn try_new(
        start: Option<Timestamp>,
        end: Option<Timestamp>,
    ) -> Result<Self, TimeRangeError> {
        if matches!((start, end), (Some(start), Some(end)) if start > end) {
            return Err(TimeRangeError::InvalidRange { start, end });
        }
        Ok(Self { start, end })
    }

    #[doc = "Returns an unbounded range containing every timestamp."]
    #[must_use]
    pub const fn all() -> Self {
        Self {
            start: None,
            end: None,
        }
    }

    #[doc = "Returns the inclusive lower bound, if one was supplied."]
    #[must_use]
    pub const fn start(self) -> Option<Timestamp> {
        self.start
    }

    #[doc = "Returns the exclusive upper bound, if one was supplied."]
    #[must_use]
    pub const fn end(self) -> Option<Timestamp> {
        self.end
    }

    #[doc = "Reports whether `timestamp` lies within this half-open range."]
    #[must_use]
    pub fn contains(self, timestamp: Timestamp) -> bool {
        self.start.is_none_or(|start| timestamp >= start)
            && self.end.is_none_or(|end| timestamp < end)
    }
}
