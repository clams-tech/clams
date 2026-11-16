#![doc = r" Stable text forms of policy choices, used in saved settings and reports."]

use std::str::FromStr;

use super::{
    AveragePeriod, CostMethod, HoldingPeriod, MatchingRule, PolicyError, ReplacementHeld,
    SelectionScope,
};

#[doc = r" Finds the choice whose name is `value`, or names every accepted choice."]
fn choose<T: Copy>(
    kind: &'static str,
    value: &str,
    all: &[T],
    name: fn(T) -> &'static str,
) -> Result<T, PolicyError> {
    all.iter()
        .copied()
        .find(|choice| name(*choice) == value)
        .ok_or_else(|| PolicyError::UnknownChoice {
            kind,
            value: value.to_owned(),
            choices: all
                .iter()
                .map(|choice| name(*choice))
                .collect::<Vec<_>>()
                .join(", "),
        })
}

impl CostMethod {
    #[doc = r" Stable lowercase name; a selection order uses its own policy name."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Select(policy) => policy.as_str(),
            Self::SpecificIdentification { .. } => "specific_identification",
            Self::PeriodicAverage(_) => "periodic_average",
            Self::PortfolioProportional => "portfolio_proportional",
            Self::TaxOptimized { .. } => "tax_optimized",
        }
    }
}

impl AveragePeriod {
    #[doc = r" Stable lowercase name."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

impl SelectionScope {
    #[doc = r" Stable lowercase name."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pool => "pool",
            Self::Custody => "custody",
        }
    }
}

impl ReplacementHeld {
    #[doc = r" Stable lowercase name."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Acquired => "acquired",
            Self::WindowEnd => "window_end",
        }
    }
}

impl HoldingPeriod {
    #[doc = r" Stable lowercase name."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::Inherited => "inherited",
        }
    }
}

impl MatchingRule {
    #[doc = r" Stable text: `same_day`, `days_after:N` or `days_before:N`."]
    #[must_use]
    pub fn as_text(self) -> String {
        match self {
            Self::SameDay => "same_day".to_owned(),
            Self::DaysAfter(days) => format!("days_after:{days}"),
            Self::DaysBefore(days) => format!("days_before:{days}"),
        }
    }
}

impl FromStr for AveragePeriod {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        choose(
            "average period",
            value,
            &[Self::Month, Self::Year],
            Self::as_str,
        )
    }
}

impl FromStr for SelectionScope {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        choose(
            "selection scope",
            value,
            &[Self::Pool, Self::Custody],
            Self::as_str,
        )
    }
}

impl FromStr for ReplacementHeld {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        choose(
            "replacement holding test",
            value,
            &[Self::Acquired, Self::WindowEnd],
            Self::as_str,
        )
    }
}

impl FromStr for HoldingPeriod {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        choose(
            "holding period",
            value,
            &[Self::Own, Self::Inherited],
            Self::as_str,
        )
    }
}

impl FromStr for MatchingRule {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let unknown = || PolicyError::UnknownChoice {
            kind: "matching rule",
            value: value.to_owned(),
            choices: "same_day, days_after:N, days_before:N".to_owned(),
        };
        if value == "same_day" {
            return Ok(Self::SameDay);
        }
        let (name, days) = value.split_once(':').ok_or_else(unknown)?;
        let days: u16 = days
            .parse()
            .map_err(|source| PolicyError::InvalidRuleDays {
                value: value.to_owned(),
                source,
            })?;
        match name {
            "days_after" => Ok(Self::DaysAfter(days)),
            "days_before" => Ok(Self::DaysBefore(days)),
            _ => Err(unknown()),
        }
    }
}
