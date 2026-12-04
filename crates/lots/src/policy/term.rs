#![doc = r" Holding-period thresholds: a count of calendar days, months or years a holding must exceed or reach."]

use std::fmt;
use std::str::FromStr;

use clams_ledger::{LocalDate, Timestamp, Zone};

use super::PolicyError;

#[doc = r" Longest threshold length, in its unit."]
pub const MAX_THRESHOLD_LENGTH: u32 = 1_200;

#[doc = r" The calendar unit a threshold counts in. A year is twelve months."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PeriodUnit {
    #[doc = r" Local calendar days."]
    Days,
    #[doc = r" Local calendar months; a day missing from the end month falls back to its last day."]
    Months,
    #[doc = r" Local calendar years of twelve months."]
    Years,
}

impl PeriodUnit {
    #[doc = r" The one-letter suffix of the text form: `d`, `m` or `y`."]
    #[must_use]
    pub const fn suffix(self) -> char {
        match self {
            Self::Days => 'd',
            Self::Months => 'm',
            Self::Years => 'y',
        }
    }

    #[doc = r" The stable name: `days`, `months` or `years`."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Days => "days",
            Self::Months => "months",
            Self::Years => "years",
        }
    }
}

#[doc = r" Whether the disposal date must pass the threshold date or may fall on it."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Boundary {
    #[doc = r" Held more than the threshold: disposed on a local date after the threshold date."]
    MoreThan,
    #[doc = r" Held at least the threshold: disposed on the threshold date or later."]
    AtLeast,
}

impl Boundary {
    #[doc = r" The stable name: `more-than` or `at-least`."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MoreThan => "more-than",
            Self::AtLeast => "at-least",
        }
    }
}

#[doc = r" A holding length: a count of calendar units and how the disposal date meets it. Its text"]
#[doc = r" form is the boundary, a colon, the length and the unit's suffix, such as `more-than:1y` or"]
#[doc = r" `at-least:12m`."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Threshold {
    length: u32,
    unit: PeriodUnit,
    boundary: Boundary,
}

impl Threshold {
    #[doc = r" Held more than one year, for naming a method whose name does not depend on its threshold."]
    pub(super) const MORE_THAN_ONE_YEAR: Self = Self {
        length: 1,
        unit: PeriodUnit::Years,
        boundary: Boundary::MoreThan,
    };

    #[doc = r" A threshold of `length` units met per `boundary`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PolicyError::InvalidThreshold`] for zero or more than [`MAX_THRESHOLD_LENGTH`]."]
    pub fn try_new(length: u32, unit: PeriodUnit, boundary: Boundary) -> Result<Self, PolicyError> {
        let threshold = Self {
            length,
            unit,
            boundary,
        };
        if length == 0 || length > MAX_THRESHOLD_LENGTH {
            return Err(PolicyError::InvalidThreshold(threshold.to_string()));
        }
        Ok(threshold)
    }

    #[doc = r" The count of units."]
    #[must_use]
    pub const fn length(&self) -> u32 {
        self.length
    }

    #[doc = r" The calendar unit."]
    #[must_use]
    pub const fn unit(&self) -> PeriodUnit {
        self.unit
    }

    #[doc = r" How the disposal date meets the threshold date."]
    #[must_use]
    pub const fn boundary(&self) -> Boundary {
        self.boundary
    }

    #[doc = r" Whether a holding acquired at `acquired` and disposed at `disposed`, both read as calendar"]
    #[doc = r" dates in `zone`, meets this threshold. The threshold date is the acquisition date plus the"]
    #[doc = r" length; when acquired on the last day of a month, a month or year threshold lands on the"]
    #[doc = r" last day of the target month (IRS Rev. Rul. 66-7), and any day missing from the end month"]
    #[doc = r" falls back to that month's last day."]
    #[must_use]
    pub fn met(&self, acquired: Timestamp, disposed: Timestamp, zone: &Zone) -> bool {
        let acquired = zone.local_date(acquired);
        let disposed = zone.local_date(disposed);
        let length = i64::from(self.length);
        let (elapsed, span) = match self.unit {
            PeriodUnit::Days => (
                i64::from(disposed.num_days_from_ce())
                    .saturating_sub(i64::from(acquired.num_days_from_ce())),
                length,
            ),
            PeriodUnit::Months | PeriodUnit::Years => {
                let span = if self.unit == PeriodUnit::Years {
                    length.saturating_mul(12)
                } else {
                    length
                };
                let elapsed = months(disposed).saturating_sub(months(acquired));
                if elapsed != span {
                    return elapsed > span;
                }
                let acquired_last = acquired
                    .succ_opt()
                    .is_none_or(|next| next.month() != acquired.month());
                let disposed_last = disposed
                    .succ_opt()
                    .is_none_or(|next| next.month() != disposed.month());
                return match (self.boundary, acquired_last) {
                    (Boundary::MoreThan, true) => false,
                    (Boundary::AtLeast, true) => disposed_last,
                    (Boundary::MoreThan, false) => disposed.day() > acquired.day(),
                    (Boundary::AtLeast, false) => disposed.day() >= acquired.day() || disposed_last,
                };
            }
        };
        match self.boundary {
            Boundary::MoreThan => elapsed > span,
            Boundary::AtLeast => elapsed >= span,
        }
    }
}

#[doc = r" Calendar months from year zero to the month of `date`."]
fn months(date: LocalDate) -> i64 {
    i64::from(date.year())
        .saturating_mul(12)
        .saturating_add(i64::from(date.month0()))
}

impl fmt::Display for Threshold {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}{}",
            self.boundary.as_str(),
            self.length,
            self.unit.suffix()
        )
    }
}

impl FromStr for Threshold {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = || PolicyError::InvalidThreshold(value.to_owned());
        let (boundary, span) = value.split_once(':').ok_or_else(invalid)?;
        let boundary = match boundary {
            "more-than" => Boundary::MoreThan,
            "at-least" => Boundary::AtLeast,
            _ => return Err(invalid()),
        };
        let unit = match span.chars().last() {
            Some('d') => PeriodUnit::Days,
            Some('m') => PeriodUnit::Months,
            Some('y') => PeriodUnit::Years,
            _ => return Err(invalid()),
        };
        let digits = span.get(..span.len().saturating_sub(1)).unwrap_or_default();
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid());
        }
        let length = digits
            .bytes()
            .try_fold(0_u32, |length, digit| {
                length
                    .checked_mul(10)?
                    .checked_add(u32::from(digit.checked_sub(b'0')?))
            })
            .ok_or_else(invalid)?;
        Self::try_new(length, unit, boundary)
    }
}
