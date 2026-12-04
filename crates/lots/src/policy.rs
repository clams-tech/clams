#![doc = r" The gains policy: which building blocks decide the cost of each disposal, validated as one value."]

mod deferral;
mod designation;
mod error;
mod names;
mod schedule;
mod term;

pub use deferral::{HoldingPeriod, LossDeferral, ReplacementHeld};
pub use designation::{Designation, MAX_DESIGNATED_LOTS};
pub use error::PolicyError;
pub use schedule::{CustodyAllocation, Cutover, CutoverMode, PolicySchedule};
pub use term::{Boundary, MAX_THRESHOLD_LENGTH, PeriodUnit, Threshold};

use clams_ledger::{Timestamp, Zone};

use crate::SelectionPolicy;

#[doc = r" The longest matching or deferral window in calendar days; a policy input bound."]
pub const MAX_WINDOW_DAYS: u16 = 366;

impl From<SelectionPolicy> for GainsPolicy {
    #[doc = r" One selection policy over the whole pool in UTC, with no rules or deferral: the lot"]
    #[doc = r" inventory's own behavior."]
    fn from(policy: SelectionPolicy) -> Self {
        Self {
            method: CostMethod::Select(policy),
            scope: SelectionScope::Pool,
            matching: Vec::new(),
            deferral: None,
            fee_policy: FeePolicy::SeparateDisposal,
            time_zone: Zone::utc(),
        }
    }
}

#[doc = r" How long-term holdings are taxed under [`CostMethod::TaxOptimized`]."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum LongTermTax {
    #[doc = r" Long-term gains are taxed at a reduced rate and long-term losses are deductible"]
    #[doc = r" (e.g., US / Australia): ST loss, LT loss, ST break-even, LT break-even, LT gain, ST gain."]
    #[default]
    ReducedRate,
    #[doc = r" Long-term gains are tax-exempt and long-term losses are non-deductible (e.g., Germany"]
    #[doc = r" s.23 EStG): ST loss, LT gain, ST break-even, LT break-even, LT loss, ST gain."]
    Exempt,
}

impl std::str::FromStr for LongTermTax {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        names::choose(
            "long-term tax treatment",
            value,
            &[Self::ReducedRate, Self::Exempt],
            Self::as_str,
        )
    }
}

#[doc = r" How Bitcoin-denominated network or routing fees are treated as disposals."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FeePolicy {
    #[doc = r" Each BTC fee leg is a separate taxable disposal whose value reduces attached principal"]
    #[doc = r" proceeds (default for non-portfolio methods)."]
    #[default]
    SeparateDisposal,
    #[doc = r" Each BTC fee leg removes Bitcoin from holdings with zero proceeds, zero cost and zero"]
    #[doc = r" realized gain (required for `PortfolioProportional`, optional for other methods)."]
    NonCession,
}

impl std::str::FromStr for FeePolicy {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        names::choose(
            "fee policy",
            value,
            &[Self::SeparateDisposal, Self::NonCession],
            Self::as_str,
        )
    }
}

#[doc = r" How the cost of the quantity left after any matching rules is decided."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CostMethod {
    #[doc = r" Consume open lots in the order of one selection policy."]
    Select(SelectionPolicy),
    #[doc = r" Consume the lots the user designated for each disposal; a disposal without a"]
    #[doc = r" designation consumes lots in the declared `undesignated` order."]
    SpecificIdentification {
        #[doc = r" Order for disposals the user did not designate."]
        undesignated: SelectionPolicy,
    },
    #[doc = r" One average unit cost per calendar period over the opening holdings and every"]
    #[doc = r" acquisition of the period, applied to every disposal of that period."]
    PeriodicAverage(AveragePeriod),
    #[doc = r" Cost is the portfolio's remaining acquisition cost times the gross price before fees"]
    #[doc = r" over the market value of the whole portfolio at the disposal (France, form 2086). Fees"]
    #[doc = r" reduce only proceeds; a fee leg is never a cession and costs nothing. A market value"]
    #[doc = r" that is unknown, for example because another digital asset is held, leaves this and every"]
    #[doc = r" later cost unknown with its evidence."]
    PortfolioProportional,
    #[doc = r" For each disposal with known proceeds, consume lots in the order that minimizes tax at"]
    #[doc = r" its price under `long_term_tax`. A lot is long-term once its holding meets `long_term`"]
    #[doc = r" in the policy's time zone. A disposal with unknown proceeds consumes lots highest unit"]
    #[doc = r" cost first (HIFO)."]
    TaxOptimized {
        #[doc = r" The holding length from which a lot is long-term."]
        long_term: Threshold,
        #[doc = r" Whether long-term gains are taxed at a reduced rate or tax-exempt."]
        long_term_tax: LongTermTax,
    },
}

#[doc = r" The calendar period of a periodic average, in the policy's time zone."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AveragePeriod {
    #[doc = r" Calendar months."]
    Month,
    #[doc = r" Calendar years."]
    Year,
}

#[doc = r" Which open lots a disposal may consume."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SelectionScope {
    #[doc = r" Every open lot of the owner pool, wherever it is held."]
    Pool,
    #[doc = r" Only lots held by the custody (wallet or account) that spends; transfers move lots."]
    Custody,
}

#[doc = r" One matching rule, applied before the cost method to every disposal in turn."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MatchingRule {
    #[doc = r" Acquisitions on the disposal's calendar day."]
    SameDay,
    #[doc = r" Acquisitions on the given number of calendar days after the disposal's day."]
    DaysAfter(u16),
    #[doc = r" Acquisitions on the given number of calendar days before the disposal's day."]
    DaysBefore(u16),
}

impl MatchingRule {
    #[doc = r" Calendar days after the disposal's day that this rule reaches."]
    #[must_use]
    pub const fn after(self) -> u16 {
        match self {
            Self::DaysAfter(days) => days,
            Self::SameDay | Self::DaysBefore(_) => 0,
        }
    }

    #[doc = r" Calendar days before the disposal's day that this rule reaches."]
    #[must_use]
    pub const fn before(self) -> u16 {
        match self {
            Self::DaysBefore(days) => days,
            Self::SameDay | Self::DaysAfter(_) => 0,
        }
    }
}

#[doc = r" One validated combination of cost method, scope, matching rules, loss deferral, fee policy and time zone."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GainsPolicy {
    method: CostMethod,
    scope: SelectionScope,
    matching: Vec<MatchingRule>,
    deferral: Option<LossDeferral>,
    fee_policy: FeePolicy,
    time_zone: Zone,
}

impl GainsPolicy {
    #[doc = r" Validates one combination. Matching rules are applied in the given order."]
    #[doc = r" Uses [`FeePolicy::NonCession`] for [`CostMethod::PortfolioProportional`] and"]
    #[doc = r" [`FeePolicy::SeparateDisposal`] for every other method; override with [`Self::with_fee_policy`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the [`PolicyError`] naming the rule or combination that cannot apply."]
    pub fn try_new(
        method: CostMethod,
        scope: SelectionScope,
        matching: Vec<MatchingRule>,
        deferral: Option<LossDeferral>,
        time_zone: Zone,
    ) -> Result<Self, PolicyError> {
        validate_rules(&matching)?;
        let lot_basis = matches!(
            method,
            CostMethod::Select(_)
                | CostMethod::SpecificIdentification { .. }
                | CostMethod::TaxOptimized { .. }
        );
        if !matching.is_empty() {
            if !matches!(method, CostMethod::Select(_)) {
                return Err(PolicyError::MatchingWithMethod);
            }
            if scope == SelectionScope::Custody {
                return Err(PolicyError::MatchingWithCustodyScope);
            }
            if deferral.is_some() {
                return Err(PolicyError::MatchingWithDeferral);
            }
        }
        if scope == SelectionScope::Custody && !lot_basis {
            return Err(PolicyError::CustodyScopeWithMethod);
        }
        validate_deferral(method, scope, deferral, lot_basis)?;
        let fee_policy = if method == CostMethod::PortfolioProportional {
            FeePolicy::NonCession
        } else {
            FeePolicy::SeparateDisposal
        };
        Ok(Self {
            method,
            scope,
            matching,
            deferral,
            fee_policy,
            time_zone,
        })
    }

    #[doc = r" Sets the policy's Bitcoin fee disposal treatment."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PolicyError::PortfolioFeePolicy`] when [`CostMethod::PortfolioProportional`]"]
    #[doc = r" is paired with [`FeePolicy::SeparateDisposal`]."]
    pub fn with_fee_policy(mut self, fee_policy: FeePolicy) -> Result<Self, PolicyError> {
        if matches!(self.method, CostMethod::PortfolioProportional)
            && matches!(fee_policy, FeePolicy::SeparateDisposal)
        {
            return Err(PolicyError::PortfolioFeePolicy);
        }
        self.fee_policy = fee_policy;
        Ok(self)
    }

    #[doc = r" How Bitcoin fee legs are treated as disposals."]
    #[must_use]
    pub const fn fee_policy(&self) -> FeePolicy {
        self.fee_policy
    }

    #[doc = r" Cost method for quantity no matching rule claims."]
    #[must_use]
    pub const fn method(&self) -> CostMethod {
        self.method
    }

    #[doc = r" Which lots a disposal may consume."]
    #[must_use]
    pub const fn scope(&self) -> SelectionScope {
        self.scope
    }

    #[doc = r" Matching rules in application order."]
    #[must_use]
    pub fn matching(&self) -> &[MatchingRule] {
        &self.matching
    }

    #[doc = r" Loss deferral, when losses on replaced units are disallowed."]
    #[must_use]
    pub const fn deferral(&self) -> Option<LossDeferral> {
        self.deferral
    }

    #[doc = r" Whether a disposal's proceeds can change what a later disposal costs: loss deferral"]
    #[doc = r" carries a disallowed loss into replacements, the portfolio method costs by the market"]
    #[doc = r" value at each disposal, and tax-optimized selection takes lots by the disposal's price."]
    #[must_use]
    pub const fn costs_depend_on_proceeds(&self) -> bool {
        self.deferral.is_some()
            || matches!(
                self.method,
                CostMethod::PortfolioProportional | CostMethod::TaxOptimized { .. }
            )
    }

    #[doc = r" Whether same-day taxable principal disposals pool their proceeds pro rata by quantity"]
    #[doc = r" (UK TCGA 1992 s.105: `AverageCost` combined with `MatchingRule::SameDay`)."]
    #[must_use]
    pub fn pools_same_day_proceeds(&self) -> bool {
        self.method == CostMethod::Select(SelectionPolicy::AverageCost)
            && self.matching.contains(&MatchingRule::SameDay)
    }

    #[doc = r" Time zone that decides calendar days and periods."]
    #[must_use]
    pub const fn time_zone(&self) -> Zone {
        self.time_zone
    }

    #[doc = r" The selection order lots are consumed in, for quantity the method does not designate."]
    #[must_use]
    pub const fn order(&self) -> SelectionPolicy {
        match self.method {
            CostMethod::Select(policy)
            | CostMethod::SpecificIdentification {
                undesignated: policy,
            } => policy,
            CostMethod::TaxOptimized { .. } => SelectionPolicy::Hifo,
            CostMethod::PeriodicAverage(_) | CostMethod::PortfolioProportional => {
                SelectionPolicy::AverageCost
            }
        }
    }

    #[doc = r" Calendar day number of `at` in the policy's time zone, counted from 1970-01-01."]
    #[must_use]
    pub fn day(&self, at: Timestamp) -> i64 {
        i64::from(self.time_zone.local_date(at).to_epoch_days())
    }

    #[doc = r" Calendar period number of `at` for a periodic average, in the policy's time zone."]
    #[must_use]
    pub fn period(&self, at: Timestamp, period: AveragePeriod) -> i64 {
        let local = self.time_zone.local_date(at);
        let year = i64::from(local.year());
        match period {
            AveragePeriod::Year => year,
            AveragePeriod::Month => year
                .saturating_mul(12)
                .saturating_add(i64::from(local.month0())),
        }
    }
}

fn validate_deferral(
    method: CostMethod,
    scope: SelectionScope,
    deferral: Option<LossDeferral>,
    lot_basis: bool,
) -> Result<(), PolicyError> {
    let Some(deferral) = deferral else {
        return Ok(());
    };
    if !lot_basis {
        return Err(PolicyError::DeferralWithMethod);
    }
    if method == CostMethod::Select(SelectionPolicy::AverageCost) {
        if scope == SelectionScope::Custody {
            return Err(PolicyError::AverageDeferralScope);
        }
        if deferral.held() != ReplacementHeld::WindowEnd {
            return Err(PolicyError::AverageDeferralHeld);
        }
    }
    Ok(())
}

fn validate_rules(matching: &[MatchingRule]) -> Result<(), PolicyError> {
    for (index, rule) in matching.iter().enumerate() {
        if matching.iter().take(index).any(|other| other == rule) {
            return Err(PolicyError::DuplicateRule(*rule));
        }
        let days = rule.after().max(rule.before());
        if *rule != MatchingRule::SameDay && days == 0 {
            return Err(PolicyError::EmptyWindow);
        }
        if days > MAX_WINDOW_DAYS {
            return Err(PolicyError::WindowTooLong);
        }
    }
    Ok(())
}
