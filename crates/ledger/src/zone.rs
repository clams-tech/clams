#![doc = "A user-chosen time zone for calendar days, periods and tax years: UTC, a fixed UTC offset or a named IANA zone whose daylight-saving rules apply."]

use std::fmt;
use std::str::FromStr;

use chrono::{
    Datelike as _, Duration, FixedOffset, MappedLocalTime, NaiveDate, NaiveDateTime, Offset,
    TimeZone, Timelike as _, Utc,
};
use thiserror::Error;

use crate::{LocalDate, Timestamp};

#[doc = "Minutes in one calendar day: a daylight-saving gap never spans a whole day."]
const MINUTES_PER_DAY: i64 = 24 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ZoneKind {
    Fixed(FixedOffset),
    Named(chrono_tz::Tz),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ZoneOffset {
    zone: ZoneKind,
    fixed: FixedOffset,
}

#[doc = "A time zone: a fixed offset east of UTC, or an IANA zone such as `Australia/Sydney`."]
#[doc = ""]
#[doc = "It reads as `UTC`, a signed `HH:MM` offset such as `+10:00` or `-04:00`, or an IANA zone"]
#[doc = "name, and prints the same way, so its text is a stable stored form."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Zone(ZoneKind);

#[doc = "Why a time zone text was refused."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error(
    "time zone {0} is not UTC, a signed HH:MM offset such as +10:00 or an IANA zone name such as Australia/Sydney"
)]
pub struct ZoneError(String);

#[doc = "Outcome of strictly resolving local midnight (`00:00:00`) for a calendar date."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidnightResolution {
    #[doc = "Local midnight maps to a unique UTC instant."]
    Unique(Timestamp),
    #[doc = "Local midnight occurs twice because clocks fall back."]
    Ambiguous(Timestamp, Timestamp),
    #[doc = "Local midnight is skipped because clocks spring forward."]
    Nonexistent,
}

impl Zone {
    #[doc = "UTC as a zero fixed offset."]
    #[must_use]
    pub fn utc() -> Self {
        Self(ZoneKind::Fixed(Utc.fix()))
    }

    #[doc = "Constructs a fixed-offset zone from signed seconds east of UTC."]
    #[must_use]
    pub const fn from_fixed_offset_seconds(offset_east_seconds: i32) -> Option<Self> {
        match FixedOffset::east_opt(offset_east_seconds) {
            Some(offset) => Some(Self(ZoneKind::Fixed(offset))),
            None => None,
        }
    }

    #[doc = "The fixed offset in seconds east of UTC, or `None` for a named zone."]
    #[must_use]
    pub const fn fixed_offset_seconds(self) -> Option<i32> {
        match self.0 {
            ZoneKind::Fixed(offset) => Some(offset.local_minus_utc()),
            ZoneKind::Named(_) => None,
        }
    }

    #[doc = "The first instant of the local calendar `date`: local midnight, the earlier instant"]
    #[doc = "when midnight occurs twice, or the end of a daylight-saving gap that skips midnight."]
    #[doc = "`None` when the date lies outside the representable range."]
    #[must_use]
    pub fn day_start(self, date: LocalDate) -> Option<Timestamp> {
        let naive = date.inner();
        let midnight = naive.and_hms_opt(0, 0, 0)?;
        (0..MINUTES_PER_DAY).find_map(|minute| {
            let local = midnight.checked_add_signed(Duration::minutes(minute))?;
            if local.date() != naive {
                return None;
            }
            self.0
                .from_local_datetime(&local)
                .earliest()
                .map(|instant| Timestamp::from_inner(instant.with_timezone(&Utc)))
        })
    }

    #[doc = "The UTC offset of this zone at `instant`, in signed seconds east of UTC."]
    #[must_use]
    pub fn utc_offset_seconds(self, instant: Timestamp) -> i32 {
        instant
            .inner()
            .with_timezone(&self.0)
            .offset()
            .fix()
            .local_minus_utc()
    }

    #[doc = "Resolves `instant` to its local calendar date and whether it is exact local midnight (`00:00:00`)."]
    #[doc = "Returns `None` when adding the zone's offset overflows the representable date range."]
    #[must_use]
    pub fn checked_local_date(self, instant: Timestamp) -> Option<(LocalDate, bool)> {
        let naive = instant.inner().naive_utc();
        let offset = self.0.offset_from_utc_datetime(&naive).fix();
        let local = naive.checked_add_offset(offset)?;
        let is_midnight =
            local.time().num_seconds_from_midnight() == 0 && local.time().nanosecond() == 0;
        Some((LocalDate::from_inner(local.date()), is_midnight))
    }

    #[doc = "Strictly resolves local midnight (`00:00:00`) on `date` without falling back across gaps."]
    #[doc = "Returns `None` when subtracting the zone's offset overflows UTC."]
    #[must_use]
    pub fn resolve_midnight(self, date: LocalDate) -> Option<MidnightResolution> {
        let local = date.inner().and_hms_opt(0, 0, 0)?;
        let to_utc = |offset: ZoneOffset| {
            local
                .checked_sub_offset(offset.fix())
                .map(|utc| Timestamp::from_inner(utc.and_utc()))
        };
        match self.0.offset_from_local_datetime(&local) {
            MappedLocalTime::Single(offset) => Some(MidnightResolution::Unique(to_utc(offset)?)),
            MappedLocalTime::Ambiguous(first, second) => Some(MidnightResolution::Ambiguous(
                to_utc(first)?,
                to_utc(second)?,
            )),
            MappedLocalTime::None => Some(MidnightResolution::Nonexistent),
        }
    }

    #[doc = "Converts a UTC instant into its local calendar date in this zone."]
    #[must_use]
    pub fn local_date(self, instant: Timestamp) -> LocalDate {
        let dt = instant.inner().with_timezone(&self.0);
        LocalDate::from_inner(
            NaiveDate::from_ymd_opt(dt.year(), dt.month(), dt.day())
                .unwrap_or_else(|| instant.date_utc().inner()),
        )
    }
}

fn wrap(zone: ZoneKind, local: MappedLocalTime<FixedOffset>) -> MappedLocalTime<ZoneOffset> {
    local.map(|fixed| ZoneOffset { zone, fixed })
}

impl TimeZone for ZoneKind {
    type Offset = ZoneOffset;

    fn from_offset(offset: &ZoneOffset) -> Self {
        offset.zone
    }

    fn offset_from_local_date(&self, local: &NaiveDate) -> MappedLocalTime<ZoneOffset> {
        let fixed = match self {
            Self::Fixed(offset) => offset.offset_from_local_date(local),
            Self::Named(zone) => zone
                .offset_from_local_date(local)
                .map(|offset| offset.fix()),
        };
        wrap(*self, fixed)
    }

    fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> MappedLocalTime<ZoneOffset> {
        let fixed = match self {
            Self::Fixed(offset) => offset.offset_from_local_datetime(local),
            Self::Named(zone) => zone
                .offset_from_local_datetime(local)
                .map(|offset| offset.fix()),
        };
        wrap(*self, fixed)
    }

    fn offset_from_utc_date(&self, utc: &NaiveDate) -> ZoneOffset {
        let fixed = match self {
            Self::Fixed(offset) => *offset,
            Self::Named(zone) => zone.offset_from_utc_date(utc).fix(),
        };
        ZoneOffset { zone: *self, fixed }
    }

    fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> ZoneOffset {
        let fixed = match self {
            Self::Fixed(offset) => *offset,
            Self::Named(zone) => zone.offset_from_utc_datetime(utc).fix(),
        };
        ZoneOffset { zone: *self, fixed }
    }
}

impl Offset for ZoneOffset {
    fn fix(&self) -> FixedOffset {
        self.fixed
    }
}

impl fmt::Display for ZoneOffset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.fixed, formatter)
    }
}

impl FromStr for Zone {
    type Err = ZoneError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "UTC" {
            return Ok(Self::utc());
        }
        let refused = || ZoneError(text.to_owned());
        if text.starts_with(['+', '-']) {
            return text
                .parse()
                .map(|offset| Self(ZoneKind::Fixed(offset)))
                .or(Err(refused()));
        }
        text.parse()
            .map(|tz| Self(ZoneKind::Named(tz)))
            .or(Err(refused()))
    }
}

impl fmt::Display for Zone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            ZoneKind::Fixed(offset) if offset.local_minus_utc() == 0 => formatter.write_str("UTC"),
            ZoneKind::Fixed(offset) => fmt::Display::fmt(&offset, formatter),
            ZoneKind::Named(zone) => formatter.write_str(zone.name()),
        }
    }
}

impl serde::Serialize for Zone {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Zone {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_str(&text).map_err(serde::de::Error::custom)
    }
}
