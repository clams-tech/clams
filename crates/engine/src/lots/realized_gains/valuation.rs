#![doc = "Values a disposal at the rate stored for its recognition hour."]

use clams_ledger::Amount;
use clams_lots::realized_gains::SignedAmount;
use clams_lots::{Basis, DisposalOutcome, EvidenceRef, Leg, fiat_value};
use clams_rates::{CurrencyPair, UtcHour};
use clams_reports::realized_gains::{Proceeds, ProceedsValue};

use super::types::{DisposalRate, RealizedGainsError};
use crate::rates::RateLookup;

pub(super) struct Valuation {
    pub(super) proceeds: Proceeds,
    pub(super) rate: DisposalRate,
}

#[doc = r" How a cost method treats an attached Bitcoin fee leg relative to its principal."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FeeMode {
    #[doc = r" Fee Bitcoin is a separate taxable disposal whose value also reduces principal proceeds."]
    SeparateLeg,
    #[doc = r" Proportional portfolio (form 2086): fee Bitcoin is not a cession, so principal keeps its"]
    #[doc = r" net received value while the fee enters `selling_expense` to form the gross price."]
    Portfolio,
    #[doc = r" Non-cession fee policy on a non-portfolio method: fee Bitcoin removes quantity with zero"]
    #[doc = r" basis and zero proceeds without a rate lookup or deduction from principal proceeds."]
    NonCession,
}

#[doc = r" Attached Bitcoin fee expense for one principal leg: known amount or unknown evidence."]
#[derive(Clone, Debug)]
pub(super) enum AttachedExpense {
    #[doc = r" Known fiat value of attached fee Bitcoin."]
    Known(Amount),
    #[doc = r" An attached fee Bitcoin leg lacked a usable rate."]
    Unknown(EvidenceRef),
}

impl AttachedExpense {
    pub(super) fn from_proceeds(proceeds: &Proceeds) -> Self {
        match proceeds.value() {
            ProceedsValue::Known(amount) => Self::Known(amount.magnitude()),
            ProceedsValue::Unknown { reference } => Self::Unknown(reference.clone()),
        }
    }

    pub(super) fn combine(self, other: Self) -> Result<Self, RealizedGainsError> {
        match (self, other) {
            (Self::Known(left), Self::Known(right)) => Ok(Self::Known(left.checked_add(right)?)),
            (Self::Unknown(reference), _) | (_, Self::Unknown(reference)) => {
                Ok(Self::Unknown(reference))
            }
        }
    }
}

#[doc = r" Values a disposal at the rate stored for its recognition hour."]
#[doc = r""]
#[doc = r" Only a rate whose window covers the hour yields known proceeds, rounded down to the pool's"]
#[doc = r" basis precision. A stale or missing rate yields explicitly unknown proceeds whose evidence"]
#[doc = r" names the pair and hour, so a gap is never filled with a default."]
pub(super) fn value_disposal(
    outcome: &DisposalOutcome,
    pair: &CurrencyPair,
    hour: UtcHour,
    lookup: RateLookup,
) -> Result<Valuation, RealizedGainsError> {
    let (value, evidence, rate) = match lookup {
        RateLookup::Found(rate) => {
            let price = crate::lots::rate_price(&rate)?;
            let total = fiat_value(
                outcome.disposal.quantity(),
                price,
                outcome.scope.basis_precision(),
            )?;
            let evidence = super::super::rate_reference(pair, &rate)?
                .as_str()
                .to_owned();
            (
                Basis::Known(total),
                evidence,
                DisposalRate::Applied { hour, rate },
            )
        }
        RateLookup::Stale { rate, age_hours } => {
            let reference = EvidenceRef::try_new(&format!(
                "rate-stale:{pair}:{}:age-{age_hours}h",
                hour.unix_seconds()
            ))?;
            (
                Basis::Unknown {
                    reference: reference.clone(),
                },
                reference.as_str().to_owned(),
                DisposalRate::Stale {
                    hour,
                    rate,
                    age_hours,
                },
            )
        }
        RateLookup::Missing => {
            let reference =
                EvidenceRef::try_new(&format!("rate-missing:{pair}:{}", hour.unix_seconds()))?;
            (
                Basis::Unknown {
                    reference: reference.clone(),
                },
                reference.as_str().to_owned(),
                DisposalRate::Missing { hour },
            )
        }
    };
    Ok(Valuation {
        proceeds: Proceeds::try_new(
            outcome.scope.basis_asset(),
            outcome.scope.basis_precision(),
            value,
            EvidenceRef::try_new(&evidence)?,
        )?,
        rate,
    })
}

#[doc = "Takes principal proceeds from the journal; unmatched transfer proceeds remain unknown."]
pub(super) fn journal_proceeds(
    outcome: &DisposalOutcome,
    total: Option<Amount>,
) -> Result<Valuation, RealizedGainsError> {
    Ok(Valuation {
        proceeds: Proceeds::try_new(
            outcome.scope.basis_asset(),
            outcome.scope.basis_precision(),
            total.map_or_else(
                || Basis::Unknown {
                    reference: outcome.disposal.evidence().clone(),
                },
                Basis::Known,
            ),
            outcome.disposal.evidence().clone(),
        )?,
        rate: DisposalRate::Journal,
    })
}

#[doc = "Zero proceeds with journal evidence for a non-cession fee leg."]
pub(super) fn non_cession_fee_valuation(
    outcome: &DisposalOutcome,
) -> Result<Valuation, RealizedGainsError> {
    zero_journal_valuation(outcome, "fee-not-a-cession")
}

#[doc = "Zero proceeds with journal evidence for a non-realization disposal (gift out, donation)."]
pub(super) fn non_realization_valuation(
    outcome: &DisposalOutcome,
) -> Result<Valuation, RealizedGainsError> {
    zero_journal_valuation(outcome, "non-realization")
}

#[doc = "Zero proceeds with journal evidence for a write-off disposal (lost keys, worthless holding)."]
pub(super) fn write_off_valuation(
    outcome: &DisposalOutcome,
) -> Result<Valuation, RealizedGainsError> {
    zero_journal_valuation(outcome, "write-off-zero-proceeds")
}

fn zero_journal_valuation(
    outcome: &DisposalOutcome,
    evidence: &str,
) -> Result<Valuation, RealizedGainsError> {
    let precision = outcome.scope.basis_precision();
    Ok(Valuation {
        proceeds: Proceeds::try_new(
            outcome.scope.basis_asset(),
            precision,
            Basis::Known(Amount::zero(precision)?),
            EvidenceRef::try_new(evidence)?,
        )?,
        rate: DisposalRate::Journal,
    })
}

#[doc = r" Deducts a known selling expense from a disposal's proceeds with no floor."]
pub(super) fn less_expense(
    principal: Valuation,
    expense: Amount,
) -> Result<Valuation, RealizedGainsError> {
    let proceeds = match principal.proceeds.value() {
        ProceedsValue::Known(_) => principal.proceeds.less_expense(expense)?,
        ProceedsValue::Unknown { .. } => return Ok(principal),
    };
    Ok(Valuation {
        proceeds,
        rate: principal.rate,
    })
}

#[doc = r" Adds a known fiat fee rebate to a disposal's proceeds."]
fn plus_rebate(principal: Valuation, rebate: Amount) -> Result<Valuation, RealizedGainsError> {
    let proceeds = match principal.proceeds.value() {
        ProceedsValue::Known(_) => principal.proceeds.plus_rebate(rebate)?,
        ProceedsValue::Unknown { .. } => return Ok(principal),
    };
    Ok(Valuation {
        proceeds,
        rate: principal.rate,
    })
}

#[doc = r" Marks known proceeds unknown because a required attached selling expense is unknown."]
fn unknown_from_expense(
    principal: Valuation,
    reference: &EvidenceRef,
) -> Result<Valuation, RealizedGainsError> {
    let proceeds = &principal.proceeds;
    if matches!(proceeds.value(), ProceedsValue::Unknown { .. }) {
        return Ok(principal);
    }
    Ok(Valuation {
        proceeds: Proceeds::try_new(
            proceeds.asset(),
            proceeds.precision(),
            Basis::Unknown {
                reference: reference.clone(),
            },
            proceeds.evidence().clone(),
        )?,
        rate: principal.rate,
    })
}

#[doc = r" A disposal's valuation after fee treatment, with its selling expense and lone fee cost."]
pub(super) struct Treated {
    pub(super) disposal: Valuation,
    #[doc = r" Known value of a fee with no sale or payment attached, reported as a fee cost."]
    pub(super) fee_cost: Option<Amount>,
    #[doc = r" Known total selling expense (fiat fee plus attached BTC fee) for portfolio gross price."]
    pub(super) selling_expense: Option<Amount>,
}

#[doc = r" Applies the fee rules to one valued disposal, its signed fiat fee/rebate and any attached BTC fee."]
#[doc = r""]
#[doc = r" A positive fiat selling fee reduces proceeds and enters `selling_expense`; a negative fiat"]
#[doc = r" fee (net rebate) increases proceeds. Under [`FeeMode::SeparateLeg`], an attached BTC fee"]
#[doc = r" also reduces proceeds; under [`FeeMode::Portfolio`], it only enters `selling_expense` (or"]
#[doc = r" marks proceeds unknown when unvalued). A lone fee leg outside the portfolio method reports"]
#[doc = r" its value as `fee_cost`."]
pub(super) fn treat_fees(
    leg: Leg,
    mode: FeeMode,
    mut disposal: Valuation,
    fiat_fee: Option<SignedAmount>,
    attached: Option<AttachedExpense>,
) -> Result<Treated, RealizedGainsError> {
    let mut selling_expense = None;
    match fiat_fee {
        Some(SignedAmount::NonNegative(fee)) => {
            selling_expense = Some(fee);
            disposal = less_expense(disposal, fee)?;
        }
        Some(SignedAmount::Negative(rebate)) => {
            disposal = plus_rebate(disposal, rebate)?;
        }
        None => {}
    }
    if let Some(attached) = attached {
        match attached {
            AttachedExpense::Known(amount) => {
                if mode == FeeMode::SeparateLeg {
                    disposal = less_expense(disposal, amount)?;
                }
                selling_expense = match selling_expense {
                    Some(existing) => Some(existing.checked_add(amount)?),
                    None => Some(amount),
                };
            }
            AttachedExpense::Unknown(reference) => {
                disposal = unknown_from_expense(disposal, &reference)?;
            }
        }
        return Ok(Treated {
            disposal,
            fee_cost: None,
            selling_expense,
        });
    }
    let fee_cost = match (leg, mode, disposal.proceeds.value()) {
        (Leg::Fee, FeeMode::SeparateLeg, ProceedsValue::Known(value)) => Some(value.magnitude()),
        _ => None,
    };
    Ok(Treated {
        disposal,
        fee_cost,
        selling_expense,
    })
}

#[doc = r" Proceeds for an out-of-period disposal. They are validated but never reported."]
pub(super) fn unreported_proceeds(
    outcome: &DisposalOutcome,
) -> Result<Proceeds, RealizedGainsError> {
    Ok(Proceeds::try_new(
        outcome.scope.basis_asset(),
        outcome.scope.basis_precision(),
        Basis::Unknown {
            reference: EvidenceRef::try_new("outside-period")?,
        },
        EvidenceRef::try_new("outside-period")?,
    )?)
}
