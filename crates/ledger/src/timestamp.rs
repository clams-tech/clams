#![doc = "Clams-owned UTC instant and local calendar date wrappers encapsulating `chrono`."]

use std::fmt;
use std::str::FromStr;

use chrono::{Datelike as _, Days, SecondsFormat, TimeDelta, Timelike as _};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

#[doc = "Failure to parse an RFC 3339 timestamp."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid RFC 3339 timestamp: {message}")]
pub struct TimestampParseError {
    message: String,
}

#[doc = "Exact UTC timestamp with nanosecond resolution."]
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(chrono::DateTime<chrono::Utc>);

impl Timestamp {
    #[doc = "The Unix epoch (`1970-01-01T00:00:00Z`)."]
    pub const UNIX_EPOCH: Self = Self(chrono::DateTime::<chrono::Utc>::UNIX_EPOCH);

    #[doc = "The earliest representable UTC timestamp."]
    pub const MIN: Self = Self(chrono::DateTime::<chrono::Utc>::MIN_UTC);

    #[doc = "The latest representable UTC timestamp."]
    pub const MAX: Self = Self(chrono::DateTime::<chrono::Utc>::MAX_UTC);

    #[doc = "Constructs a UTC timestamp from Unix seconds and sub-second nanoseconds."]
    #[must_use]
    pub const fn from_timestamp(secs: i64, nsecs: u32) -> Option<Self> {
        match chrono::DateTime::from_timestamp(secs, nsecs) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    #[doc = "Constructs a UTC timestamp from Unix milliseconds."]
    #[must_use]
    pub const fn from_timestamp_millis(millis: i64) -> Option<Self> {
        match chrono::DateTime::from_timestamp_millis(millis) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    #[doc = "Constructs a UTC timestamp from Unix nanoseconds."]
    #[must_use]
    pub const fn from_timestamp_nanos(nanos: i64) -> Self {
        Self(chrono::DateTime::from_timestamp_nanos(nanos))
    }

    #[doc = "Parses an RFC 3339 timestamp and converts it to UTC."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns [`TimestampParseError`] if `value` is not valid RFC 3339."]
    pub fn parse_from_rfc3339(value: &str) -> Result<Self, TimestampParseError> {
        let parsed =
            chrono::DateTime::parse_from_rfc3339(value).map_err(|error| TimestampParseError {
                message: error.to_string(),
            })?;
        if parsed.timestamp_subsec_nanos() >= 1_000_000_000 {
            return Err(TimestampParseError {
                message: "leap seconds are outside the supported timestamp range".to_owned(),
            });
        }
        Ok(Self(parsed.with_timezone(&chrono::Utc)))
    }

    #[doc = "Returns whole non-leap seconds since the Unix epoch."]
    #[must_use]
    pub const fn timestamp(self) -> i64 {
        self.0.timestamp()
    }

    #[doc = "Returns sub-second nanoseconds (`0..=999_999_999`)."]
    #[must_use]
    pub const fn timestamp_subsec_nanos(self) -> u32 {
        self.0.timestamp_subsec_nanos()
    }

    #[doc = "Returns whole milliseconds since the Unix epoch."]
    #[must_use]
    pub const fn timestamp_millis(self) -> i64 {
        self.0.timestamp_millis()
    }

    #[doc = "Returns sub-second nanoseconds, returning `None` if outside `i64`."]
    #[must_use]
    pub const fn timestamp_nanos_opt(self) -> Option<i64> {
        self.0.timestamp_nanos_opt()
    }

    #[doc = "Formats as RFC 3339 UTC with automatic sub-second precision."]
    #[must_use]
    pub fn to_rfc3339(self) -> String {
        self.0.to_rfc3339()
    }

    #[doc = "Formats as RFC 3339 UTC (`Z` suffix) with automatic sub-second precision."]
    #[must_use]
    pub fn to_rfc3339_utc(self) -> String {
        self.0.to_rfc3339_opts(SecondsFormat::AutoSi, true)
    }

    #[doc = "Formats as RFC 3339 UTC (`Z` suffix) truncated to whole seconds."]
    #[must_use]
    pub fn to_rfc3339_seconds(self) -> String {
        self.0.to_rfc3339_opts(SecondsFormat::Secs, true)
    }

    #[doc = "Formats as RFC 3339 UTC (`Z` suffix) with millisecond precision."]
    #[must_use]
    pub fn to_rfc3339_millis(self) -> String {
        self.0.to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    #[doc = "Formats with a `strftime`-style format string in UTC."]
    #[must_use]
    pub fn format_utc(self, pattern: &str) -> String {
        self.0.format(pattern).to_string()
    }

    #[doc = "Returns the UTC calendar year."]
    #[must_use]
    pub fn year(self) -> i32 {
        self.0.year()
    }

    #[doc = "Returns the UTC calendar month (`1..=12`)."]
    #[must_use]
    pub fn month(self) -> u32 {
        self.0.month()
    }

    #[doc = "Returns the UTC calendar day of month (`1..=31`)."]
    #[must_use]
    pub fn day(self) -> u32 {
        self.0.day()
    }

    #[doc = "Returns the UTC hour (`0..=23`)."]
    #[must_use]
    pub fn hour(self) -> u32 {
        self.0.hour()
    }

    #[doc = "Returns the UTC minute (`0..=59`)."]
    #[must_use]
    pub fn minute(self) -> u32 {
        self.0.minute()
    }

    #[doc = "Returns the UTC second (`0..=59`)."]
    #[must_use]
    pub fn second(self) -> u32 {
        self.0.second()
    }

    #[doc = "Returns the UTC date."]
    #[must_use]
    pub fn date_utc(self) -> LocalDate {
        LocalDate(self.0.date_naive())
    }

    #[doc = "Adds `seconds` to this timestamp, returning `None` on overflow."]
    #[must_use]
    pub fn checked_add_seconds(self, seconds: i64) -> Option<Self> {
        self.0
            .checked_add_signed(TimeDelta::seconds(seconds))
            .map(Self)
    }

    #[doc = "Adds `nanoseconds` to this timestamp, returning `None` on overflow."]
    #[must_use]
    pub fn checked_add_nanos(self, nanoseconds: i64) -> Option<Self> {
        self.0
            .checked_add_signed(TimeDelta::nanoseconds(nanoseconds))
            .map(Self)
    }

    #[doc = "Adds `days` to this timestamp, returning `None` on overflow."]
    #[must_use]
    pub fn checked_add_days(self, days: i64) -> Option<Self> {
        self.0.checked_add_signed(TimeDelta::days(days)).map(Self)
    }

    #[doc = "Subtracts `seconds` from this timestamp, returning `None` on overflow."]
    #[must_use]
    pub fn checked_sub_seconds(self, seconds: i64) -> Option<Self> {
        self.0
            .checked_sub_signed(TimeDelta::seconds(seconds))
            .map(Self)
    }

    #[doc = "Returns `self - earlier` in nanoseconds when it fits in `i128`."]
    #[must_use]
    pub fn signed_nanoseconds_since(self, earlier: Self) -> Option<i128> {
        let delta = self.0.signed_duration_since(earlier.0);
        let secs = i128::from(delta.num_seconds());
        let nanos = i128::from(delta.subsec_nanos());
        secs.checked_mul(1_000_000_000)?.checked_add(nanos)
    }

    #[doc = "Returns `self - earlier` in whole seconds."]
    #[must_use]
    pub fn signed_seconds_since(self, earlier: Self) -> i64 {
        self.0.signed_duration_since(earlier.0).num_seconds()
    }

    #[doc = "Returns the duration between `earlier` and `self`, or `None` if `self < earlier`."]
    #[must_use]
    pub fn duration_since(self, earlier: Self) -> Option<std::time::Duration> {
        if self.0 < earlier.0 {
            return None;
        }
        let delta = self.0.signed_duration_since(earlier.0);
        if let (Ok(secs), Ok(nanos)) = (
            u64::try_from(delta.num_seconds()),
            u32::try_from(delta.subsec_nanos()),
        ) {
            Some(std::time::Duration::new(secs, nanos))
        } else {
            None
        }
    }

    pub(crate) const fn inner(self) -> chrono::DateTime<chrono::Utc> {
        self.0
    }

    pub(crate) const fn from_inner(inner: chrono::DateTime<chrono::Utc>) -> Self {
        Self(inner)
    }
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, formatter)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl FromStr for Timestamp {
    type Err = TimestampParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse_from_rfc3339(text)
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_rfc3339())
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

#[doc = "Proleptic Gregorian calendar date without time zone."]
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDate(chrono::NaiveDate);

impl LocalDate {
    #[doc = "Constructs a calendar date from `year`, 1-based `month`, and 1-based `day`."]
    #[must_use]
    pub const fn from_ymd_opt(year: i32, month: u32, day: u32) -> Option<Self> {
        match chrono::NaiveDate::from_ymd_opt(year, month, day) {
            Some(date) => Some(Self(date)),
            None => None,
        }
    }

    #[doc = "Returns the calendar year."]
    #[must_use]
    pub fn year(self) -> i32 {
        self.0.year()
    }

    #[doc = "Returns the 1-based month (`1..=12`)."]
    #[must_use]
    pub fn month(self) -> u32 {
        self.0.month()
    }

    #[doc = "Returns the 0-based month (`0..=11`)."]
    #[must_use]
    pub fn month0(self) -> u32 {
        self.0.month0()
    }

    #[doc = "Returns the 1-based day of month (`1..=31`)."]
    #[must_use]
    pub fn day(self) -> u32 {
        self.0.day()
    }

    #[doc = "Returns the number of days since December 31, 0000 BC."]
    #[must_use]
    pub fn num_days_from_ce(self) -> i32 {
        self.0.num_days_from_ce()
    }

    #[doc = "Returns the number of whole days since the Unix epoch (`1970-01-01`)."]
    #[must_use]
    pub const fn to_epoch_days(self) -> i32 {
        self.0.to_epoch_days()
    }

    #[doc = "Returns whether this date falls on a Monday."]
    #[must_use]
    pub fn is_monday(self) -> bool {
        self.0.weekday() == chrono::Weekday::Mon
    }

    #[doc = "Returns the following calendar day, if representable."]
    #[must_use]
    pub const fn succ_opt(self) -> Option<Self> {
        match self.0.succ_opt() {
            Some(date) => Some(Self(date)),
            None => None,
        }
    }

    #[doc = "Adds `days` days to this date, returning `None` on overflow."]
    #[must_use]
    pub fn checked_add_days(self, days: u64) -> Option<Self> {
        self.0.checked_add_days(Days::new(days)).map(Self)
    }

    #[doc = "Subtracts `days` days from this date, returning `None` on underflow."]
    #[must_use]
    pub fn checked_sub_days(self, days: u64) -> Option<Self> {
        self.0.checked_sub_days(Days::new(days)).map(Self)
    }

    pub(crate) const fn inner(self) -> chrono::NaiveDate {
        self.0
    }

    pub(crate) const fn from_inner(inner: chrono::NaiveDate) -> Self {
        Self(inner)
    }
}

impl fmt::Debug for LocalDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, formatter)
    }
}

impl fmt::Display for LocalDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl FromStr for LocalDate {
    type Err = TimestampParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        chrono::NaiveDate::from_str(text)
            .map(Self)
            .map_err(|error| TimestampParseError {
                message: error.to_string(),
            })
    }
}
