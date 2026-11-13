#![doc = "Exact capital exposure and averages with explicit source coverage."]
use super::BalancePeriod;
use crate::{ReportCoverage, ReportStatus};
use clams_ledger::{ExactRatio, RatioError};
#[doc = "Native capital exposure for one selected period."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeWeightedReport {
    pub(super) precision: u8,
    pub(super) period: BalancePeriod,
    pub(super) coverage: ReportCoverage,
    pub(super) integral_minor_unit_nanoseconds: Option<u128>,
    pub(super) duration_nanoseconds: u128,
}
impl TimeWeightedReport {
    #[doc = "Conditional native-unit average; absent for unknown opening or zero duration."]
    #[doc = "# Errors"]
    #[doc = "Returns exact ratio overflow."]
    pub fn observed_average(&self) -> Result<Option<ExactRatio>, RatioError> {
        let Some(area) = self.integral_minor_unit_nanoseconds else {
            return Ok(None);
        };
        if self.duration_nanoseconds == 0 {
            return Ok(None);
        }
        ExactRatio::new(area, self.duration_nanoseconds)?
            .checked_div(ExactRatio::new(
                10_u128
                    .checked_pow(u32::from(self.precision))
                    .ok_or(RatioError::Overflow)?,
                1,
            )?)
            .map(Some)
    }
    #[doc = "Average available only with complete supporting source history and a known opening."]
    #[doc = "# Errors"]
    #[doc = "Returns exact ratio overflow."]
    pub fn definitive_average(&self) -> Result<Option<ExactRatio>, RatioError> {
        if self.coverage.status() != ReportStatus::Complete {
            return Ok(None);
        }
        self.observed_average()
    }
    #[doc = "Requested half-open period."]
    #[must_use]
    pub const fn period(&self) -> BalancePeriod {
        self.period
    }
    #[doc = "Source completeness supplied by the caller."]
    #[must_use]
    pub const fn coverage(&self) -> &ReportCoverage {
        &self.coverage
    }
    #[doc = "Native minor-unit nanoseconds; absent when opening capital is unknown."]
    #[must_use]
    pub const fn exposure_minor_ns(&self) -> Option<u128> {
        self.integral_minor_unit_nanoseconds
    }
    #[doc = "Exact selected duration in nanoseconds."]
    #[must_use]
    pub const fn duration_ns(&self) -> u128 {
        self.duration_nanoseconds
    }
    #[doc = "Source completeness with unknown opening capital retained."]
    #[must_use]
    pub fn status(&self) -> ReportStatus {
        match self.coverage.status() {
            ReportStatus::Complete if self.integral_minor_unit_nanoseconds.is_none() => {
                ReportStatus::Unknown
            }
            status
            @ (ReportStatus::Complete | ReportStatus::Incomplete | ReportStatus::Unknown) => status,
        }
    }
}
