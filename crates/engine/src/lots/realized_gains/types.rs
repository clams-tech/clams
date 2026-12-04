#![doc = "Realized gains request: assets, owned accounts, currency, method and period."]

use clams_ledger::Revision;
use clams_rates::{FiatCode, Rate, UtcHour};
use clams_reports::ReportStatus;
use clams_reports::realized_gains::{
    DisposalGains, DisposalLeg, GainsError, GainsLimits, GainsRange, GainsReport,
};
use clams_storage_sqlite::api::PublishedGeneration;

use crate::lots::LotsError;
use crate::rates::RatesError;
use clams_lots::{Basis, DisposalTreatment, PolicySchedule, RowTerms, Settlement};
use clams_storage_sqlite::api::journal::JournalReadLimits;

#[doc = r" Folds the active journal generation and selects the reporting period."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct RealizedGainsRequest {
    #[doc = "Registered reporting currency for costs and proceeds."]
    pub fiat: FiatCode,
    #[doc = "Gains policies over the whole supporting history, each event settled under the one in force at it."]
    pub policy: PolicySchedule,
    #[doc = "Exact retained source network; absent selects every network separately."]
    pub network: Option<String>,
    #[doc = "Per-page journal read bounds."]
    pub read_limits: JournalReadLimits,
    #[doc = r" Presentation period by economic recognition time (inclusive start, exclusive end)."]
    pub range: GainsRange,
    #[doc = r" Bounds on disposals processed, rows emitted and coverage issues retained."]
    pub limits: GainsLimits,
}

impl RealizedGainsRequest {
    #[doc = r" Builds a realized-gains request using default per-page journal read limits."]
    #[must_use]
    pub fn new(
        fiat: FiatCode,
        policy: PolicySchedule,
        range: GainsRange,
        limits: GainsLimits,
    ) -> Self {
        Self {
            fiat,
            policy,
            network: None,
            read_limits: JournalReadLimits::default(),
            range,
            limits,
        }
    }

    #[doc = r" Restricts the report to one exact source network."]
    #[must_use]
    pub fn with_network(mut self, network: Option<String>) -> Self {
        self.network = network;
        self
    }

    #[doc = r" Overrides the per-page journal read bounds."]
    #[must_use]
    pub fn with_read_limits(mut self, read_limits: JournalReadLimits) -> Self {
        self.read_limits = read_limits;
        self
    }
}

#[doc = r" The evidence behind one disposal's proceeds: the journal itself or a stored exchange rate."]
#[non_exhaustive]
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
    #[doc = r" Final, or provisional when a policy window was still open at the end of the data."]
    pub settlement: Settlement,
    #[doc = r" Policy facts of each row, in row order; empty when the method alone selected every row."]
    pub terms: Vec<RowTerms>,
    #[doc = r" Known total selling expense (fiat fee plus attached BTC fee) on this disposal leg."]
    pub selling_expense: Option<clams_ledger::Amount>,
    #[doc = r" Tax realization treatment applied to this disposal leg."]
    pub treatment: DisposalTreatment,
}

#[doc = r" Opening, period-acquired and closing Bitcoin inventory quantities and basis for a reporting period."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeriodInventorySummary {
    #[doc = r" Bitcoin held at the start of the reporting period (zero for an unbounded start)."]
    pub opening_quantity: clams_ledger::Amount,
    #[doc = r" Cost basis held at the start of the reporting period."]
    pub opening_basis: Basis,
    #[doc = r" Bitcoin acquired during the reporting period."]
    pub acquired_quantity: clams_ledger::Amount,
    #[doc = r" Cost basis of Bitcoin acquired during the reporting period."]
    pub acquired_basis: Basis,
    #[doc = r" Bitcoin held at the end of the reporting period (or end of history when unbounded)."]
    pub closing_quantity: clams_ledger::Amount,
    #[doc = r" Cost basis held at the end of the reporting period."]
    pub closing_basis: Basis,
}

#[doc = r" Why a saved lot designation was not applied; it is kept and never an accounting issue."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DesignationUnused {
    #[doc = r" No disposal leg with the designation's lot identity and leg occurs in the reported networks."]
    NoDisposal,
    #[doc = r" No gains policy's cost method is specific identification, so none uses a designation."]
    Method,
}

impl DesignationUnused {
    #[doc = r" Stable lowercase name used in machine-readable output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoDisposal => "no_disposal",
            Self::Method => "method",
        }
    }
}

#[doc = r" A saved lot designation the report did not apply, named by disposal lot and leg."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnusedDesignation {
    #[doc = r" Generated disposal lot identity the designation names."]
    pub disposal_lot_id: String,
    #[doc = r" Principal or fee leg it names."]
    pub leg: DisposalLeg,
    #[doc = r" Why it was not applied."]
    pub reason: DesignationUnused,
}

#[doc = r" A validated realized-gains report bound to one journal generation and lot method."]
#[non_exhaustive]
#[derive(Debug)]
pub struct RealizedGainsReceipt {
    #[doc = r" Exact source network, or unscoped when no source network was retained."]
    pub network: String,
    #[doc = r" Totals, origin and coverage from the pure projection."]
    pub report: GainsReport,
    #[doc = r" Gains policies the disposals were costed under, each at the events it was in force for."]
    pub policy: PolicySchedule,
    #[doc = r" Disposal legs in the period whose cost can still change because a policy window or"]
    #[doc = r" period was open at the end of the data; any makes the report incomplete."]
    pub provisional_disposals: u64,
    #[doc = r" Losses in the period disallowed by loss deferral and carried into replacement lots."]
    pub disallowed_loss: clams_ledger::Amount,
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
    #[doc = r" Saved designations no disposal of the reported networks used, in identity and leg order."]
    pub unused_designations: Vec<UnusedDesignation>,
    #[doc = r" Journal generation the lots were folded from."]
    pub generation: PublishedGeneration,
    #[doc = r" Root revision observed by the repeatable report view."]
    pub root_revision: Revision,
    #[doc = r" Opening, acquired and closing Bitcoin inventory for the reporting period."]
    pub summary: PeriodInventorySummary,
    pub(super) rows: Vec<super::row::RealizedGainsRow>,
}

#[doc = r" Realized-gains read, valuation or calculation failure."]
#[non_exhaustive]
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
    #[doc = r" The pure calculation returned a different period selection than the request implied."]
    #[error("period selection disagrees between valuation and calculation")]
    Inconsistent,
    #[doc = r" The gains policy or a designation was rejected."]
    #[error(transparent)]
    Policy(#[from] clams_lots::PolicyError),
    #[doc = r" The gains ledger could not settle the history under the policy."]
    #[error(transparent)]
    Ledger(#[from] clams_lots::LedgerError),
    #[doc = r" CSV output failed."]
    #[error(transparent)]
    Csv(#[from] csv::Error),
}
