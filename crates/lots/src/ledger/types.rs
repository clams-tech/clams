#![doc = r" Ledger inputs, settled outputs and errors."]

use std::collections::BTreeMap;
use std::str::FromStr;

use clams_ledger::{Amount, Timestamp};
use thiserror::Error;

use crate::realized_gains::{DisposalGains, DisposalLeg, GainsError, Proceeds};
use crate::{
    Basis, CustodyId, Disposal, LotError, LotTotals, MatchingRule, OpenLot, PolicyError, Valuation,
};

#[doc = r" Tax realization treatment of one disposal event."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DisposalTreatment {
    #[doc = r" Ordinary taxable sale, payment or exchange."]
    #[default]
    Taxable,
    #[doc = r" Disposes of lots from inventory without realizing taxable gain or loss (e.g., gift"]
    #[doc = r" given, charitable donation or spousal no-gain/no-loss transfer)."]
    NonRealization,
    #[doc = r" Lost, stolen or burned units removed from inventory at zero proceeds."]
    WriteOff,
}

impl DisposalTreatment {
    #[doc = r" Stable lowercase name used in storage, reports and plugins."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Taxable => "taxable",
            Self::NonRealization => "non_realization",
            Self::WriteOff => "write_off",
        }
    }
}

impl FromStr for DisposalTreatment {
    type Err = PolicyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "taxable" => Ok(Self::Taxable),
            "non_realization" => Ok(Self::NonRealization),
            "write_off" => Ok(Self::WriteOff),
            _ => Err(PolicyError::UnknownChoice {
                kind: "disposal treatment",
                value: value.to_owned(),
                choices: "taxable, non_realization, write_off".to_owned(),
            }),
        }
    }
}

#[doc = r" Per-cession French Form 2086 state for one proportional-portfolio row."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortfolioTerms {
    #[doc = r" Global portfolio market value immediately before the cession (Box 212), when known."]
    pub portfolio_value: Option<Amount>,
    #[doc = r" Remaining total acquisition cost (PTA) before the cession (Boxes 220/221)."]
    pub pta_before: Basis,
    #[doc = r" Remaining total acquisition cost (PTA) after subtracting this cession's fraction."]
    pub pta_after: Basis,
}

#[doc = r" Point-in-time inventory state of a [`super::GainsLedger`], reconciled with its policy."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerSnapshot {
    #[doc = r" Total remaining quantity and known/unknown basis across active and grandfathered lots."]
    pub totals: LotTotals,
    #[doc = r" Open lots in key order (synthetic pool lots for average-cost positions)."]
    pub lots: Vec<OpenLot>,
    #[doc = r" Remaining quantity per custody, excluding zero balances."]
    pub custody: BTreeMap<CustodyId, Amount>,
    #[doc = r" Remaining proportional-portfolio acquisition cost (PTA) when that method is active."]
    pub portfolio_cost: Option<Basis>,
}

#[doc = r" One disposal leg as the ledger receives it, with what its cost may depend on."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerDisposal {
    #[doc = r" The accepted disposal: identity, time, custody and quantity."]
    pub disposal: Disposal,
    #[doc = r" Principal or fee leg."]
    pub leg: DisposalLeg,
    #[doc = r" Proceeds of this leg, known or unknown, in the pool's basis asset."]
    pub proceeds: Proceeds,
    #[doc = r" Known value of the fee attached to this principal leg (fiat fee plus attached BTC fee)."]
    pub selling_expense: Option<Amount>,
    #[doc = r" Market price per bitcoin at the disposal, which values the whole portfolio for the"]
    #[doc = r" proportional portfolio method; other methods ignore it."]
    pub market: Option<Valuation>,
    #[doc = r" Whether this disposal is taxable, non-realization, or a zero-proceeds write-off."]
    pub treatment: DisposalTreatment,
    #[doc = r" Synthetic unknown-basis acquisition when part or all of this leg had no prior recorded funding."]
    pub history_gap: Option<Box<crate::Acquisition>>,
}

#[doc = r" Whether a settled disposal's cost can still change."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    #[doc = r" Every window or period the policy looks at closed within the data."]
    Final,
    #[doc = r" The data ended before a window or period closed; later data can change this cost."]
    Provisional,
}

impl Settlement {
    #[doc = r" Stable lowercase name used in reports."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Final => "final",
            Self::Provisional => "provisional",
        }
    }
}

#[doc = r" What matched one row's units to the disposal."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchedBy {
    #[doc = r" A matching rule of the policy."]
    Rule(MatchingRule),
    #[doc = r" The user's designation for this disposal leg."]
    Designation,
    #[doc = r" The policy's cost method."]
    Method,
    #[doc = r" The pooled position of an average method; the row names no acquisition."]
    Pool,
}

impl MatchedBy {
    #[doc = r" Stable text: `rule:` and the rule's text, `designation`, `method` or `pool`."]
    #[must_use]
    pub fn as_text(self) -> String {
        match self {
            Self::Rule(rule) => format!("rule:{}", rule.as_text()),
            Self::Designation => "designation".to_owned(),
            Self::Method => "method".to_owned(),
            Self::Pool => "pool".to_owned(),
        }
    }
}

#[doc = r" Policy facts of one gain row, in the order of the disposal's rows."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowTerms {
    #[doc = r" What matched the row."]
    pub matched_by: MatchedBy,
    #[doc = r" Disallowed loss of an earlier disposal carried in this row's cost basis, rounded down."]
    pub basis_adjustment: Option<Amount>,
    #[doc = r" The part of this row's loss that is disallowed because its units were replaced."]
    pub disallowed_loss: Option<Amount>,
    #[doc = r" Whether this row came from a segregated grandfathered pre-cutover pool."]
    pub grandfathered: bool,
    #[doc = r" Proportional-portfolio cession state (Form 2086 boxes 212/220/221), when applicable."]
    pub portfolio: Option<PortfolioTerms>,
}

#[doc = r" One disposal leg whose cost the policy decided."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledDisposal {
    #[doc = r" Selections, cost and allocated proceeds."]
    pub gains: DisposalGains,
    #[doc = r" Final, or provisional because a window was still open at the end of the data."]
    pub settlement: Settlement,
    #[doc = r" Policy facts of each row of `gains`, in the same order."]
    pub rows: Vec<RowTerms>,
    #[doc = r" Tax realization treatment of this disposal leg."]
    pub treatment: DisposalTreatment,
    #[doc = r" Known total selling expense associated with this disposal leg, when any."]
    pub selling_expense: Option<Amount>,
}

#[doc = r" Why a designation could not be applied when its disposal was processed."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DesignationProblem {
    #[doc = r" No open lot has the designated identity."]
    #[error("acquisition lot {0} is not open")]
    UnknownLot(String),
    #[doc = r" The lot is open in another custody than the one spending."]
    #[error("acquisition lot {0} is held by another custody than the one spending")]
    OtherCustody(String),
    #[doc = r" The lot holds less than designated."]
    #[error(
        "acquisition lot {lot} has {remaining} sats open, less than the {designated} designated"
    )]
    Excess {
        #[doc = r" The designated lot."]
        lot: String,
        #[doc = r" Satoshis designated."]
        designated: Amount,
        #[doc = r" Satoshis open."]
        remaining: Amount,
    },
    #[doc = r" The designated quantities do not add up to the disposal."]
    #[error("designated {designated} sats but the leg disposes of {disposed} sats")]
    Total {
        #[doc = r" Sum of designated satoshis."]
        designated: Amount,
        #[doc = r" Satoshis the leg disposes of."]
        disposed: Amount,
    },
}

#[doc = r" A user's choice a cutover from pool scope to custody scope could not honor in full; the"]
#[doc = r" global rule allocated the rest, so the report needs review."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CutoverProblem {
    #[doc = r" A custody allocation named more than the lot had open or the custody held."]
    #[error(
        "custody allocation of {designated} sats of lot {lot} to {custody} applied only {applied} sats, because the lot had fewer open or the custody held fewer at the gains policy change; correct the allocation"
    )]
    Allocation {
        #[doc = r" Custody the allocation names."]
        custody: String,
        #[doc = r" Acquisition lot it names."]
        lot: String,
        #[doc = r" Satoshis designated."]
        designated: Amount,
        #[doc = r" Satoshis applied."]
        applied: Amount,
    },
}

#[doc = r" One problem raised at the cutover instant `at`; an accounting issue of the report."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutoverIssue {
    #[doc = r" When the later policy took effect."]
    pub at: Timestamp,
    #[doc = r" What could not be allocated."]
    pub problem: CutoverProblem,
}

#[doc = r" Why the ledger could not settle its input."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LedgerError {
    #[doc = r" A designation was invalid when its disposal was processed; it is never replaced."]
    #[error(
        "lot designation for disposal {disposal} {leg} is invalid: {problem}; correct it with designation set or remove it with designation delete"
    )]
    Designation {
        #[doc = r" Disposal lot identity."]
        disposal: String,
        #[doc = r" Leg name."]
        leg: &'static str,
        #[doc = r" What is wrong."]
        problem: DesignationProblem,
    },
    #[doc = r" Two designations name the same disposal leg."]
    #[error("disposal {0} has more than one designation for the same leg")]
    DuplicateDesignation(String),
    #[doc = r" An event arrived before an earlier one."]
    #[error("ledger events must arrive in causal order")]
    OutOfOrder,
    #[doc = r" An arrival has no departed lots."]
    #[error("transfer arrival has no matching departure")]
    MissingTransfer,
    #[doc = r" The lots held at a gains policy change differ from the custodies' holdings."]
    #[error(
        "the open lots at a gains policy change do not match the custodies' holdings; report this inconsistency"
    )]
    CutoverInventory,
    #[doc = r" The proportional portfolio method needs the market price at every disposal."]
    #[error("the proportional portfolio method needs a market price for every disposal")]
    MissingMarket,
    #[doc = r" The lot inventory rejected an operation."]
    #[error(transparent)]
    Lot(#[from] LotError),
    #[doc = r" Gain allocation failed."]
    #[error(transparent)]
    Gains(#[from] GainsError),
    #[doc = r" Exact amount arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] clams_ledger::AmountError),
}
