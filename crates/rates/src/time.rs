#![doc = r" UTC hour type with its supported timestamp range."]
use std::fmt;

use crate::error::ModelError;

const SECONDS_PER_HOUR: i64 = 3600;
const MIN_UNIX_SECONDS: i64 = 1_230_768_000;
const MAX_TIMESTAMP_DIGITS: usize = 12;
const MAX_UNIX_SECONDS: i64 = 4_102_444_800;

#[doc = "A whole UTC hour between 2009-01-01 and 2100-01-01, stored as hours since the Unix epoch."]
#[doc = ""]
#[doc = "Alignment to the hour is guaranteed by construction, so rates and requests cannot carry"]
#[doc = "sub-hour timestamps."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcHour(i64);

impl UtcHour {
    #[doc = "Build from Unix seconds that fall exactly on an hour boundary."]
    #[doc = ""]
    #[doc = "```"]
    #[doc = "use clams_rates::UtcHour;"]
    #[doc = ""]
    #[doc = "assert_eq!(UtcHour::from_unix_seconds(1_704_067_200)?.unix_seconds(), 1_704_067_200);"]
    #[doc = "assert!(UtcHour::from_unix_seconds(1_704_067_201).is_err());"]
    #[doc = "# Ok::<(), clams_rates::ModelError>(())"]
    #[doc = "```"]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects unaligned or out-of-range values."]
    pub const fn from_unix_seconds(seconds: i64) -> Result<Self, ModelError> {
        if seconds % SECONDS_PER_HOUR != 0 {
            return Err(ModelError::UnalignedTimestamp);
        }
        Self::from_hours(seconds / SECONDS_PER_HOUR)
    }

    #[doc = "Parse plain decimal Unix seconds on an hour boundary, such as `1704067200`."]
    #[doc = ""]
    #[doc = "Signs, whitespace, and text longer than 12 digits are rejected."]
    #[doc = ""]
    #[doc = "```"]
    #[doc = "use clams_rates::UtcHour;"]
    #[doc = ""]
    #[doc = "assert!(UtcHour::parse_unix_seconds(\"1704067200\").is_ok());"]
    #[doc = "assert!(UtcHour::parse_unix_seconds(\"+1704067200\").is_err());"]
    #[doc = "```"]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects malformed, unaligned, or out-of-range text."]
    pub fn parse_unix_seconds(text: &str) -> Result<Self, ModelError> {
        let plain = !text.is_empty()
            && text.len() <= MAX_TIMESTAMP_DIGITS
            && text.bytes().all(|byte| byte.is_ascii_digit());
        if !plain {
            return Err(ModelError::InvalidTimestamp);
        }
        let seconds = text.parse::<i64>().map_err(ModelError::TimestampOverflow)?;
        Self::from_unix_seconds(seconds)
    }

    #[doc = "Round Unix seconds down to the containing hour."]
    #[doc = ""]
    #[doc = "```"]
    #[doc = "use clams_rates::UtcHour;"]
    #[doc = ""]
    #[doc = "assert_eq!(UtcHour::floor_unix_seconds(1_704_070_799)?.unix_seconds(), 1_704_067_200);"]
    #[doc = "# Ok::<(), clams_rates::ModelError>(())"]
    #[doc = "```"]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects out-of-range values."]
    pub const fn floor_unix_seconds(seconds: i64) -> Result<Self, ModelError> {
        Self::from_hours(seconds.div_euclid(SECONDS_PER_HOUR))
    }

    #[doc = "Build from whole hours since the Unix epoch."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects hours outside 2009-01-01 through 2100-01-01."]
    pub const fn from_hours(hours: i64) -> Result<Self, ModelError> {
        if hours < MIN_UNIX_SECONDS / SECONDS_PER_HOUR
            || hours > MAX_UNIX_SECONDS / SECONDS_PER_HOUR
        {
            return Err(ModelError::TimestampOutOfRange);
        }
        Ok(Self(hours))
    }

    #[doc = "Hours since the Unix epoch."]
    #[must_use]
    pub const fn hours(self) -> i64 {
        self.0
    }

    #[doc = "Unix seconds at the start of this hour."]
    #[must_use]
    pub const fn unix_seconds(self) -> i64 {
        self.0.saturating_mul(SECONDS_PER_HOUR)
    }

    #[doc = "Whole hours from `earlier` to this hour; negative when `earlier` is later."]
    #[doc = ""]
    #[doc = "Both hours are bounded to 2009 through 2100, so the difference is always exact."]
    #[must_use]
    pub const fn hours_since(self, earlier: Self) -> i64 {
        self.0.saturating_sub(earlier.0)
    }

    #[doc = "Number of hours in the window from `start` through this hour, both inclusive."]
    #[must_use]
    pub const fn inclusive_hours_from(self, start: Self) -> i64 {
        self.hours_since(start).saturating_add(1)
    }

    #[doc = "Move forward by `hours`, which may be negative to move back."]
    #[doc = ""]
    #[doc = "```"]
    #[doc = "use clams_rates::UtcHour;"]
    #[doc = ""]
    #[doc = "let hour = UtcHour::from_unix_seconds(1_704_067_200)?;"]
    #[doc = "assert_eq!(hour.checked_add_hours(1)?.unix_seconds(), 1_704_070_800);"]
    #[doc = "assert!(hour.checked_add_hours(i64::MAX).is_err());"]
    #[doc = "# Ok::<(), clams_rates::ModelError>(())"]
    #[doc = "```"]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a result that overflows or leaves 2009-01-01 through 2100-01-01."]
    pub fn checked_add_hours(self, hours: i64) -> Result<Self, ModelError> {
        self.0
            .checked_add(hours)
            .ok_or(ModelError::TimestampOutOfRange)
            .and_then(Self::from_hours)
    }
}

impl fmt::Display for UtcHour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.unix_seconds())
    }
}
