#![doc = "Integrates timestamp-aggregated native capital without retaining the report stream."]
use super::{BalanceError, BalanceEvent, BalancePeriod, TimeWeightedReport};
use crate::ReportCoverage;
use clams_ledger::{Amount, DateTime, EntrySide, Utc};
#[doc = "Streaming exact capital exposure with an explicit optional opening quantity."]
#[derive(Debug, Clone)]
pub struct TimeWeightedProjector {
    report: TimeWeightedReport,
    instant: DateTime<Utc>,
    balance: Option<i128>,
    pending: i128,
    negative_tolerance: u128,
}
impl TimeWeightedProjector {
    #[doc = "Starts a native balance series; earlier events establish the period's opening balance."]
    #[doc = "The caller supplies source-ordered events, quantity precision and any source-specific negative tolerance."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid elapsed time or exact arithmetic overflow."]
    pub fn new(
        precision: u8,
        period: BalancePeriod,
        opening: Option<Amount>,
        coverage: ReportCoverage,
        negative_tolerance: u64,
    ) -> Result<Self, BalanceError> {
        let balance = opening.map(|amount| amount.value().mantissa());
        Ok(Self {
            report: TimeWeightedReport {
                precision,
                period,
                coverage,
                integral_minor_unit_nanoseconds: balance.map(|_| 0),
                duration_nanoseconds: nanos(period.start, period.end)?,
            },
            instant: period.start,
            balance,
            pending: 0,
            negative_tolerance: u128::from(negative_tolerance),
        })
    }
    #[doc = "Adds one timestamp's changes; all changes at an instant are combined before checking capital."]
    #[doc = "# Errors"]
    #[doc = "Returns negative capital outside the supplied tolerance or exact arithmetic overflow."]
    pub fn push(&mut self, event: &BalanceEvent) -> Result<(), BalanceError> {
        if event.timestamp > self.instant {
            self.advance(event.timestamp)?;
        }
        if event.timestamp < self.report.period.end {
            for change in &event.changes {
                let amount = change.amount.value().mantissa();
                let delta = match change.side {
                    EntrySide::Debit => amount,
                    EntrySide::Credit => amount.checked_neg().ok_or(BalanceError::Overflow)?,
                };
                self.pending = self
                    .pending
                    .checked_add(delta)
                    .ok_or(BalanceError::Overflow)?;
            }
        }
        Ok(())
    }
    fn advance(&mut self, next: DateTime<Utc>) -> Result<(), BalanceError> {
        if let Some(balance) = self.balance {
            let adjusted = balance
                .checked_add(self.pending)
                .ok_or(BalanceError::Overflow)?;
            if adjusted < 0 && adjusted.unsigned_abs() > self.negative_tolerance {
                return Err(BalanceError::Negative);
            }
            let effective = adjusted.max(0).unsigned_abs();
            let start = self.instant.min(self.report.period.end);
            let end = next.min(self.report.period.end).max(start);
            let area = effective
                .checked_mul(nanos(start, end)?)
                .ok_or(BalanceError::Overflow)?;
            self.report.integral_minor_unit_nanoseconds = Some(
                self.report
                    .integral_minor_unit_nanoseconds
                    .ok_or(BalanceError::Overflow)?
                    .checked_add(area)
                    .ok_or(BalanceError::Overflow)?,
            );
            self.balance = Some(adjusted);
        }
        self.pending = 0;
        self.instant = next;
        Ok(())
    }
    #[doc = "Missing attribution leaves capital and exposure unknown."]
    pub fn mark_partial(&mut self) {
        self.report.coverage.mark_partial();
        self.balance = None;
        self.report.integral_minor_unit_nanoseconds = None;
    }
    #[doc = "Includes the last balance through the exclusive period end."]
    #[doc = "# Errors"]
    #[doc = "Returns negative capital outside tolerance or exact arithmetic overflow."]
    pub fn finish(mut self) -> Result<TimeWeightedReport, BalanceError> {
        self.advance(self.instant.max(self.report.period.end))?;
        Ok(self.report)
    }
}
fn nanos(start: DateTime<Utc>, end: DateTime<Utc>) -> Result<u128, BalanceError> {
    let timestamp = |value: DateTime<Utc>| {
        i128::from(value.timestamp())
            .checked_mul(1_000_000_000)
            .and_then(|seconds| seconds.checked_add(i128::from(value.timestamp_subsec_nanos())))
    };
    let elapsed = timestamp(end)
        .zip(timestamp(start))
        .and_then(|(end, start)| end.checked_sub(start))
        .ok_or(BalanceError::Overflow)?;
    if elapsed < 0 {
        return Err(BalanceError::Period);
    }
    Ok(elapsed.unsigned_abs())
}
