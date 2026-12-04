#![doc = "Time-weighted periods and signed native balance effects."]
use clams_ledger::{Amount, EntrySide, Timestamp};
use thiserror::Error;
#[doc = "Half-open integration interval."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalancePeriod {
    #[doc = "Inclusive start."]
    pub start: Timestamp,
    #[doc = "Exclusive end."]
    pub end: Timestamp,
}
#[doc = "A balance increase or decrease in the caller's native unit."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceChange {
    #[doc = "Debit increases capital and credit decreases it."]
    pub side: EntrySide,
    #[doc = "Exact nonnegative magnitude."]
    pub amount: Amount,
}
#[doc = "Balance effects booked at one source timestamp."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceEvent {
    #[doc = "Booking time, in source order."]
    pub timestamp: Timestamp,
    #[doc = "Native balance effects."]
    pub changes: Vec<BalanceChange>,
}
#[doc = "A calculation could not represent the requested capital exposure."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BalanceError {
    #[doc = "The period has negative elapsed time."]
    #[error("time-weighted period ends before its start")]
    Period,
    #[doc = "A timestamp's capital balance exceeds its allowed negative tolerance."]
    #[error("negative Lightning capital after timestamp aggregation")]
    Negative,
    #[doc = "Exact arithmetic exceeded its representation."]
    #[error("time-weighted arithmetic overflow")]
    Overflow,
}
