#![doc = r" A user-chosen time zone for calendar days, periods and tax years: UTC, a fixed UTC offset or a named IANA zone whose daylight-saving rules apply."]

use std::fmt;
use std::str::FromStr;

use chrono::{
    DateTime, Duration, FixedOffset, MappedLocalTime, NaiveDate, NaiveDateTime, Offset, TimeZone,
    Utc,
};
use thiserror::Error;

#[doc = r" Minutes in one calendar day: a daylight-saving gap never spans a whole day."]
const MINUTES_PER_DAY: i64 = 24 * 60;

#[doc = r" A time zone: a fixed offset east of UTC, or an IANA zone such as `Australia/Sydney`."]
#[doc = r""]
#[doc = r" It reads as `UTC`, a signed `HH:MM` offset such as `+10:00` or `-04:00`, or an IANA zone"]
#[doc = r" name, and prints the same way, so its text is a stable stored form."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    #[doc = r" A fixed offset with no daylight-saving changes."]
    Fixed(FixedOffset),
    #[doc = r" A named IANA zone, with its historical and daylight-saving offsets."]
    Named(chrono_tz::Tz),
}

#[doc = r" The offset a [`Zone`] applies at one instant, remembering the zone it came from."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneOffset {
    zone: Zone,
    fixed: FixedOffset,
}

#[doc = r" Why a time zone text was refused."]
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error(
    "time zone {0} is not UTC, a signed HH:MM offset such as +10:00 or an IANA zone name such as Australia/Sydney"
)]
pub struct ZoneError(String);

impl Zone {
    #[doc = r" UTC as a zero fixed offset."]
    #[must_use]
    pub fn utc() -> Self {
        Self::Fixed(Utc.fix())
    }

    #[doc = r" The fixed offset, or `None` for a named zone, whose offset depends on the instant."]
    #[must_use]
    pub const fn fixed(self) -> Option<FixedOffset> {
        match self {
            Self::Fixed(offset) => Some(offset),
            Self::Named(_) => None,
        }
    }

    #[doc = r" The first instant of the local calendar `date`: local midnight, the earlier instant"]
    #[doc = r" when midnight occurs twice, or the end of a daylight-saving gap that skips midnight."]
    #[doc = r" `None` when the date lies outside the representable range."]
    #[must_use]
    pub fn day_start(self, date: NaiveDate) -> Option<DateTime<Utc>> {
        let midnight = date.and_hms_opt(0, 0, 0)?;
        (0..MINUTES_PER_DAY).find_map(|minute| {
            let local = midnight.checked_add_signed(Duration::minutes(minute))?;
            if local.date() != date {
                return None;
            }
            self.from_local_datetime(&local)
                .earliest()
                .map(|instant| instant.with_timezone(&Utc))
        })
    }
}

fn wrap(zone: Zone, local: MappedLocalTime<FixedOffset>) -> MappedLocalTime<ZoneOffset> {
    local.map(|fixed| ZoneOffset { zone, fixed })
}

impl TimeZone for Zone {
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
            return text.parse().map(Self::Fixed).or(Err(refused()));
        }
        text.parse().map(Self::Named).or(Err(refused()))
    }
}

impl fmt::Display for Zone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(offset) if offset.local_minus_utc() == 0 => formatter.write_str("UTC"),
            Self::Fixed(offset) => fmt::Display::fmt(offset, formatter),
            Self::Named(zone) => formatter.write_str(zone.name()),
        }
    }
}
