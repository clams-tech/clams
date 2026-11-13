#![doc = "Realized gains request: assets, owned accounts, currency, method and period."]

use clams_ledger::Revision;
use clams_rates::{FiatCode, Rate, UtcHour};
use clams_reports::ReportStatus;
use clams_reports::realized_gains::{
    DisposalGains, GainsError, GainsLimits, GainsRange, GainsReport,
};
use clams_storage_sqlite::api::PublishedGeneration;

use crate::lots::LotsError;
use crate::rates::RatesError;
use clams_lots::SelectionPolicy;
use clams_storage_sqlite::api::journal::JournalReadLimits;

#[doc = r" Folds the active journal generation and selects the reporting period."]
#[derive(Clone, Debug)]
pub struct RealizedGainsRequest {
    #[doc = "Registered reporting currency for costs and proceeds."]
    pub fiat: FiatCode,
    #[doc = "Lot selection method applied to the whole supporting history."]
    pub method: SelectionPolicy,
    #[doc = "Exact retained source network; absent selects every network separately."]
    pub network: Option<String>,
    #[doc = "Per-page journal read bounds."]
    pub read_limits: JournalReadLimits,
    #[doc = r" Presentation period by economic recognition time (inclusive start, exclusive end)."]
    pub range: GainsRange,
    #[doc = r" Bounds on disposals processed, rows emitted and coverage issues retained."]
    pub limits: GainsLimits,
}

#[doc = r" The evidence behind one disposal's proceeds: the journal itself or a stored exchange rate."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DisposalRate {
    #[doc = "Journal folding supplies proceeds from a recorded settlement or a manual price."]
    Journal,
    #[doc = r" The rate stored at or before the disposal hour covers it; proceeds are valued from it."]
    Applied {
        #[doc = r" The disposal's recognition time floored to the UTC hour."]
        hour: UtcHour,
        #[doc = r" The stored rate used, with its hour, granularity and source."]
        rate: Rate,
    },
    #[doc = r" A stored rate exists but is older than its granularity window. Proceeds are unknown."]
    Stale {
        #[doc = r" The disposal hour."]
        hour: UtcHour,
        #[doc = r" The nearest earlier stored rate, shown as evidence only."]
        rate: Rate,
        #[doc = r" Whole hours between that rate and the disposal hour."]
        age_hours: i64,
    },
    #[doc = r" No rate is stored at or before the disposal hour. Proceeds are unknown."]
    Missing {
        #[doc = r" The disposal hour."]
        hour: UtcHour,
    },
}

#[doc = r" One disposal leg with its calculated rows and the rate evidence behind its proceeds."]
#[derive(Clone, Debug)]
pub(super) struct ValuedDisposal {
    #[doc = r" Exact selections, basis and allocated proceeds from the pure calculation."]
    pub gains: DisposalGains,
    #[doc = r" The rate evidence for the proceeds."]
    pub rate: DisposalRate,
}

#[doc = r" A validated realized-gains report bound to one journal generation and lot method."]
#[derive(Debug)]
pub struct RealizedGainsReceipt {
    #[doc = r" Exact source network, or unscoped when no source network was retained."]
    pub network: String,
    #[doc = r" Totals, selection policy, origin and coverage from the pure projection."]
    pub report: GainsReport,
    #[doc = r" Reporting currency the proceeds are valued in."]
    pub fiat: FiatCode,
    #[doc = r" Disposal legs in the period whose proceeds are unknown for want of a usable rate."]
    pub rate_gap_disposals: u64,
    #[doc = r" Known value of fee bitcoin not deducted from any disposal's proceeds: fees with no"]
    #[doc = r" sale or payment attached, such as transfers, channel opens and closes and sweeps. Their"]
    #[doc = r" own gains are in the totals."]
    pub fee_cost: clams_ledger::Amount,
    #[doc = r" Bitcoin spent that no earlier posting funded; each is unknown-basis inventory and"]
    #[doc = r" prevents a complete report."]
    pub history_gaps: u64,
    #[doc = r" Overall status: complete only when the pure report is complete, no rate gap exists and"]
    #[doc = r" no spend lacks funding."]
    pub status: ReportStatus,
    #[doc = r" Journal generation the lots were folded from."]
    pub generation: PublishedGeneration,
    #[doc = r" Root revision observed by the repeatable report view."]
    pub root_revision: Revision,
    pub(super) rows: Vec<super::row::RealizedGainsRow>,
}

#[doc = r" Realized-gains read, valuation or calculation failure."]
#[derive(Debug, thiserror::Error)]
pub enum RealizedGainsError {
    #[doc = r" Folding the journal generation failed."]
    #[error(transparent)]
    Fold(#[from] LotsError),
    #[doc = r" Stored exchange-rate failure."]
    #[error(transparent)]
    Rates(#[from] RatesError),
    #[doc = r" The pure calculation rejected the stream; archive with corrected inputs."]
    #[error(transparent)]
    Gains(#[from] GainsError),
    #[doc = r" A lot-domain value was rejected."]
    #[error(transparent)]
    Lots(#[from] clams_lots::LotError),
    #[doc = r" Exact amount arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] clams_ledger::AmountError),
    #[doc = r" Fiat arithmetic overflowed the exact representation."]
    #[error("fiat valuation overflowed the exact amount representation")]
    Overflow(#[source] rust_decimal::Error),
    #[doc = r" Quantity times price overflowed the exact decimal representation."]
    #[error("fiat valuation product overflowed the exact decimal representation")]
    ProductOverflow,
    #[doc = r" The pure calculation returned a different period selection than the request implied."]
    #[error("period selection disagrees between valuation and calculation")]
    Inconsistent,
    #[doc = r" CSV output failed."]
    #[error(transparent)]
    Csv(#[from] csv::Error),
}
