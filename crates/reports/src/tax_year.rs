#![doc = r" A reporting tax year: one year from the month and day that start it, read in a time zone, as a half-open span of instants."]

use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Days, NaiveDate, Utc};
use clams_ledger::Zone;

#[doc = r" Earliest tax year a report may cover."]
pub const FIRST_TAX_YEAR: i32 = 2009;
#[doc = r" Latest tax year a report may cover."]
pub const LAST_TAX_YEAR: i32 = 2099;
#[doc = r" A year with no February 29, to test that a start day exists every year."]
const COMMON_YEAR: i32 = 2001;

#[doc = r" Why a tax year was rejected."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TaxYearError {
    #[doc = r" The year is outside [`FIRST_TAX_YEAR`] to [`LAST_TAX_YEAR`]."]
    #[error("a tax year must be {FIRST_TAX_YEAR} to {LAST_TAX_YEAR}, not {0}")]
    Year(i32),
    #[doc = r" The start is not a `MM-DD` month and day that every year has."]
    #[error(
        "a tax year start must be MM-DD, a month and day every year has such as 01-01 or 04-06, not {0}"
    )]
    Start(String),
}

#[doc = r" The month and day a tax year starts on, such as January 1 or April 6."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaxYearStart {
    month: u32,
    day: u32,
}

impl TaxYearStart {
    #[doc = r" January 1: the calendar year."]
    pub const JANUARY_FIRST: Self = Self { month: 1, day: 1 };

    fn date(self, year: i32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(year, self.month, self.day)
    }
}

impl Default for TaxYearStart {
    fn default() -> Self {
        Self::JANUARY_FIRST
    }
}

impl FromStr for TaxYearStart {
    type Err = TaxYearError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let refused = || TaxYearError::Start(text.to_owned());
        let (month, day) = text.split_once('-').ok_or_else(refused)?;
        if month.len() != 2 || day.len() != 2 {
            return Err(refused());
        }
        let start = Self {
            month: month.parse().or(Err(refused()))?,
            day: day.parse().or(Err(refused()))?,
        };
        start.date(COMMON_YEAR).ok_or_else(refused)?;
        Ok(start)
    }
}

impl fmt::Display for TaxYearStart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:02}-{:02}", self.month, self.day)
    }
}

#[doc = r" The tax year that starts in `year` on its start day, read in a time zone: from the first"]
#[doc = r" instant of that local day, inclusive, to the first instant of the same day a year later,"]
#[doc = r" exclusive. Days follow the zone's daylight-saving rules."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxYear {
    year: i32,
    start_day: TaxYearStart,
    zone: Zone,
    first_day: NaiveDate,
    last_day: NaiveDate,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

impl TaxYear {
    #[doc = r" The tax year starting in `year` on `start_day`, in `zone`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`TaxYearError::Year`] outside [`FIRST_TAX_YEAR`] to [`LAST_TAX_YEAR`]."]
    pub fn try_new(year: i32, start_day: TaxYearStart, zone: Zone) -> Result<Self, TaxYearError> {
        if !(FIRST_TAX_YEAR..=LAST_TAX_YEAR).contains(&year) {
            return Err(TaxYearError::Year(year));
        }
        let refused = || TaxYearError::Year(year);
        let first_day = start_day.date(year).ok_or_else(refused)?;
        let next_first_day = start_day
            .date(year.checked_add(1).ok_or_else(refused)?)
            .ok_or_else(refused)?;
        Ok(Self {
            year,
            start_day,
            zone,
            first_day,
            last_day: next_first_day
                .checked_sub_days(Days::new(1))
                .ok_or_else(refused)?,
            start: zone.day_start(first_day).ok_or_else(refused)?,
            end: zone.day_start(next_first_day).ok_or_else(refused)?,
        })
    }

    #[doc = r" The year the tax year starts in."]
    #[must_use]
    pub const fn year(&self) -> i32 {
        self.year
    }

    #[doc = r" The month and day the year starts on."]
    #[must_use]
    pub const fn start_day(&self) -> TaxYearStart {
        self.start_day
    }

    #[doc = r" The time zone the year's days are read in."]
    #[must_use]
    pub const fn zone(&self) -> Zone {
        self.zone
    }

    #[doc = r" The year's first local day."]
    #[must_use]
    pub const fn first_day(&self) -> NaiveDate {
        self.first_day
    }

    #[doc = r" The year's last local day, the day before the next year's first day."]
    #[must_use]
    pub const fn last_day(&self) -> NaiveDate {
        self.last_day
    }

    #[doc = r" The first instant of the year."]
    #[must_use]
    pub const fn start(&self) -> DateTime<Utc> {
        self.start
    }

    #[doc = r" The first instant after the year."]
    #[must_use]
    pub const fn end(&self) -> DateTime<Utc> {
        self.end
    }
}
