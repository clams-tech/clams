#![doc = "Values a disposal at the rate stored for its recognition hour."]

use clams_ledger::Amount;
use clams_lots::{Basis, DisposalOutcome, EvidenceRef, Leg};
use clams_rates::{CurrencyPair, UtcHour};
use clams_reports::realized_gains::{Proceeds, ProceedsValue};
use rust_decimal::{Decimal, RoundingStrategy};

use super::types::{DisposalRate, RealizedGainsError};
use crate::rates::RateLookup;

const SATS_PER_BTC_SCALE: u32 = 8;

pub(super) struct Valuation {
    pub(super) proceeds: Proceeds,
    pub(super) rate: DisposalRate,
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
            let total = fiat_value(
                outcome.disposal.quantity(),
                rate.price(),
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

#[doc = r" Deducts an attached fee's value from its principal's proceeds as a selling expense."]
#[doc = r""]
#[doc = r" The amount realized is the proceeds reduced by the fee, with no floor: a fee worth more than"]
#[doc = r" the proceeds leaves them negative, which deepens the disposal's loss (26 CFR 1.1001-7(b)(1)(i))."]
#[doc = r" An unknown fee value leaves the principal's proceeds unknown, because the expense is"]
#[doc = r" unknown. Unknown principal proceeds stay unknown."]
pub(super) fn net_of_fee(
    principal: Valuation,
    fee: &Proceeds,
) -> Result<Valuation, RealizedGainsError> {
    let proceeds = &principal.proceeds;
    let net = match (proceeds.value(), fee.value()) {
        (ProceedsValue::Known(_), ProceedsValue::Known(expense)) => {
            proceeds.less_expense(expense.magnitude())?
        }
        (ProceedsValue::Known(_), ProceedsValue::Unknown { reference }) => Proceeds::try_new(
            proceeds.asset(),
            proceeds.precision(),
            Basis::Unknown {
                reference: reference.clone(),
            },
            proceeds.evidence().clone(),
        )?,
        (ProceedsValue::Unknown { .. }, _) => return Ok(principal),
    };
    Ok(Valuation {
        proceeds: net,
        rate: principal.rate,
    })
}

#[doc = r" A disposal's valuation after fee treatment, with its attached fee's."]
pub(super) struct Treated {
    pub(super) disposal: Valuation,
    pub(super) fee: Option<Valuation>,
    #[doc = r" Known value of a fee with no sale or payment attached, reported as a fee cost."]
    pub(super) fee_cost: Option<Amount>,
}

#[doc = r" Applies the fee rules to one valued disposal and the fee its payment carries."]
#[doc = r""]
#[doc = r" An attached fee comes off the disposal's proceeds by [`net_of_fee`] and is no fee cost. A"]
#[doc = r" fee leg with no sale or payment attached keeps its proceeds, and its known value is a fee cost."]
pub(super) fn treat_fees(
    leg: Leg,
    disposal: Valuation,
    fee: Option<Valuation>,
) -> Result<Treated, RealizedGainsError> {
    if let Some(fee) = fee {
        return Ok(Treated {
            disposal: net_of_fee(disposal, &fee.proceeds)?,
            fee: Some(fee),
            fee_cost: None,
        });
    }
    let fee_cost = match (leg, disposal.proceeds.value()) {
        (Leg::Fee, ProceedsValue::Known(value)) => Some(value.magnitude()),
        _ => None,
    };
    Ok(Treated {
        disposal,
        fee: None,
        fee_cost,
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

#[doc = r" `quantity` satoshis (three fractional digits) at `price` fiat per BTC, rounded toward zero"]
#[doc = r" to `precision` fractional digits. All arithmetic is exact."]
pub(super) fn fiat_value(
    quantity: Amount,
    price: Decimal,
    precision: u8,
) -> Result<Amount, RealizedGainsError> {
    let product = quantity
        .value()
        .checked_mul(price)
        .ok_or(RealizedGainsError::ProductOverflow)?;
    let in_btc = Decimal::try_from_i128_with_scale(
        product.mantissa(),
        product
            .scale()
            .checked_add(SATS_PER_BTC_SCALE)
            .ok_or(RealizedGainsError::ProductOverflow)?,
    )
    .map_err(RealizedGainsError::Overflow)?;
    let floored = in_btc.round_dp_with_strategy(u32::from(precision), RoundingStrategy::ToZero);
    Ok(Amount::new(floored, precision)?)
}
