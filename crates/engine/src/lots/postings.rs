#![doc = "Extracts selected native lot postings and what the journal settles in the basis asset or a fixed-quote pegged asset."]

use clams_ledger::{Amount, AmountError, AssetId, Decimal, EntrySide, JournalGroup, PostingRole};
use clams_lots::realized_gains::SignedAmount;
use clams_lots::{CarryoverBasis, DisposalTreatment, JournalInput, PostingInput};
use clams_rates::CurrencyPair;
use clams_storage_sqlite::api::event_metadata::{
    EventBtcFiatOverride, EventMetadata, EventTaxTreatment,
};

use super::{BASIS_PRECISION, LotsRequest};

#[doc = r" The journal's selected lot postings and fiat settlement, or `None` when the"]
#[doc = r" journal has no selected native asset posting."]
#[doc = r""]
#[doc = r" A basis-asset or fixed-quote pegged asset total is a purchase's cost, fees included,"]
#[doc = r" and a sale's proceeds net of basis- or pegged-asset fee postings."]
pub(super) fn journal_input(
    journal: &JournalGroup,
    request: &LotsRequest,
    metadata: &EventMetadata,
    assets: &std::collections::BTreeSet<AssetId>,
) -> Result<Option<JournalInput>, AmountError> {
    let postings = journal
        .postings()
        .iter()
        .filter(|posting| assets.contains(&posting.asset_id()))
        .map(|posting| PostingInput {
            custody: super::custody::custody_text(posting.connection_id(), posting.account_id()),
            side: posting.side(),
            amount: posting.amount(),
            owned: request.owned_accounts.contains(&posting.account_id()),
            fee: posting.role() == PostingRole::Fee,
        })
        .collect::<Vec<_>>();
    if postings.is_empty() {
        return Ok(None);
    }
    let settlement = basis_settlement(journal, request)?;
    let (price, treatment, carryover) =
        if metadata.btc_fiat_override.is_some() || metadata.tax_treatment.is_some() {
            let pair = CurrencyPair::btc_to(request.fiat.clone());
            let price = matching_rate(metadata, &pair).map(|value| value.rate);
            let (treatment, carryover) = tax_treatment(metadata, &pair)?;
            (price, treatment, carryover)
        } else {
            (None, DisposalTreatment::Taxable, None)
        };
    Ok(Some(JournalInput {
        id: journal.id().as_str().to_owned(),
        at: journal.timestamp(),
        price_override: price,
        fee_price: price,
        postings,
        settled: settlement.settled,
        proceeds: settlement.proceeds,
        fiat_fee: settlement.fiat_fee,
        treatment,
        carryover,
    }))
}

fn tax_treatment(
    metadata: &EventMetadata,
    pair: &CurrencyPair,
) -> Result<(DisposalTreatment, Option<CarryoverBasis>), AmountError> {
    let Some(treatment) = &metadata.tax_treatment else {
        return Ok((DisposalTreatment::Taxable, None));
    };
    match treatment {
        EventTaxTreatment::NonRealization => Ok((DisposalTreatment::NonRealization, None)),
        EventTaxTreatment::WriteOff => Ok((DisposalTreatment::WriteOff, None)),
        EventTaxTreatment::CarryoverBasis {
            basis,
            pair: treatment_pair,
            acquired_at,
            loss_basis,
        } => {
            if treatment_pair != &pair.to_string() {
                return Ok((DisposalTreatment::Taxable, None));
            }
            let basis = trunc_amount(*basis)?;
            let loss_basis = loss_basis.map(trunc_amount).transpose()?;
            Ok((
                DisposalTreatment::Taxable,
                Some(CarryoverBasis {
                    basis,
                    acquired_at: *acquired_at,
                    loss_basis,
                }),
            ))
        }
        _ => Ok((DisposalTreatment::Taxable, None)),
    }
}

pub(super) fn matching_rate<'metadata>(
    metadata: &'metadata EventMetadata,
    pair: &CurrencyPair,
) -> Option<&'metadata EventBtcFiatOverride> {
    metadata
        .btc_fiat_override
        .as_ref()
        .filter(|value| value.pair == pair.to_string())
}

#[derive(Default)]
struct BasisSettlement {
    settled: Option<Amount>,
    proceeds: Option<Amount>,
    fiat_fee: Option<SignedAmount>,
}

#[doc = r" Splits a journal's basis-asset and fixed-quote pegged postings into settled purchase"]
#[doc = r" cost, gross sale proceeds and basis-equivalent fees."]
#[doc = r""]
#[doc = r" Each principal leg and each charge pair balances independently in the journal, so total"]
#[doc = r" matched credits equal `principal + fee_debits + fee_credits`. When `principal > 0`, a"]
#[doc = r" purchase settles at `principal + fee_debits - fee_credits` (clamped at zero), a sale has"]
#[doc = r" gross proceeds `principal + fee_credits`, and `fiat_fee` carries the exact selling expense"]
#[doc = r" needed so `gross - fiat_fee` equals `floor(principal + fee_credits - fee_debits)`. When"]
#[doc = r" `principal == 0` (such as a deposit or withdrawal with a fiat fee or rebate), `settled`"]
#[doc = r" and `proceeds` are absent and `fiat_fee` carries signed `fee_debits - fee_credits`."]
fn basis_settlement(
    journal: &JournalGroup,
    request: &LotsRequest,
) -> Result<BasisSettlement, AmountError> {
    let mut total_credits = Decimal::ZERO;
    let mut fee_debits = Decimal::ZERO;
    let mut fee_credits = Decimal::ZERO;
    let mut matched = false;
    for totals in journal.totals() {
        let Some(rate) = settlement_rate(totals.asset_id(), totals.credits().precision(), request)
        else {
            continue;
        };
        if totals.credits().value().is_zero() {
            continue;
        }
        matched = true;
        total_credits = add_scaled(total_credits, totals.credits().value(), rate)?;
        for posting in journal.postings().iter().filter(|posting| {
            posting.asset_id() == totals.asset_id() && posting.role() == PostingRole::Fee
        }) {
            match posting.side() {
                EntrySide::Debit => {
                    fee_debits = add_scaled(fee_debits, posting.amount().value(), rate)?;
                }
                EntrySide::Credit => {
                    fee_credits = add_scaled(fee_credits, posting.amount().value(), rate)?;
                }
            }
        }
    }
    if !matched {
        return Ok(BasisSettlement::default());
    }
    let fee_total = checked_add(fee_debits, fee_credits)?;
    let principal = if total_credits >= fee_total {
        checked_sub(total_credits, fee_total)?
    } else {
        Decimal::ZERO
    };
    if principal.is_zero() {
        return non_trade_settlement(fee_debits, fee_credits);
    }
    trade_settlement(principal, fee_debits, fee_credits)
}

fn non_trade_settlement(
    fee_debits: Decimal,
    fee_credits: Decimal,
) -> Result<BasisSettlement, AmountError> {
    let fiat_fee = match fee_debits.cmp(&fee_credits) {
        std::cmp::Ordering::Greater => {
            trunc_nonzero(checked_sub(fee_debits, fee_credits)?)?.map(SignedAmount::NonNegative)
        }
        std::cmp::Ordering::Less => {
            trunc_nonzero(checked_sub(fee_credits, fee_debits)?)?.map(SignedAmount::Negative)
        }
        std::cmp::Ordering::Equal => None,
    };
    Ok(BasisSettlement {
        settled: None,
        proceeds: None,
        fiat_fee,
    })
}

fn trade_settlement(
    principal: Decimal,
    fee_debits: Decimal,
    fee_credits: Decimal,
) -> Result<BasisSettlement, AmountError> {
    let gross_cost = checked_add(principal, fee_debits)?;
    let settled_raw = if gross_cost >= fee_credits {
        checked_sub(gross_cost, fee_credits)?
    } else {
        Decimal::ZERO
    };
    let gross_raw = checked_add(principal, fee_credits)?;
    let gross_trunc = trunc_amount(gross_raw)?;
    let effective_fee = if gross_raw >= fee_debits {
        let net_trunc = trunc_amount(checked_sub(gross_raw, fee_debits)?)?;
        gross_trunc.checked_sub(net_trunc)?
    } else {
        let neg_net = ceil_amount(checked_sub(fee_debits, gross_raw)?)?;
        gross_trunc.checked_add(neg_net)?
    };
    let fiat_fee =
        (!effective_fee.value().is_zero()).then_some(SignedAmount::NonNegative(effective_fee));
    Ok(BasisSettlement {
        settled: Some(trunc_amount(settled_raw)?),
        proceeds: Some(gross_trunc),
        fiat_fee,
    })
}

fn settlement_rate(asset_id: AssetId, precision: u8, request: &LotsRequest) -> Option<Decimal> {
    if asset_id == request.basis_asset {
        return (precision == BASIS_PRECISION).then_some(Decimal::ONE);
    }
    request.fixed_quotes.get(&asset_id).copied()
}

fn add_scaled(total: Decimal, value: Decimal, rate: Decimal) -> Result<Decimal, AmountError> {
    let scaled = value.checked_mul(rate).ok_or(AmountError::Overflow {
        precision: BASIS_PRECISION,
    })?;
    checked_add(total, scaled)
}

fn checked_add(left: Decimal, right: Decimal) -> Result<Decimal, AmountError> {
    left.checked_add(right).ok_or(AmountError::Overflow {
        precision: BASIS_PRECISION,
    })
}

fn checked_sub(left: Decimal, right: Decimal) -> Result<Decimal, AmountError> {
    left.checked_sub(right).ok_or(AmountError::Underflow)
}

fn trunc_scale(value: Decimal, scale: u32) -> Result<Decimal, AmountError> {
    let Some(drop_digits) = value.scale().checked_sub(scale) else {
        return Ok(value);
    };
    if drop_digits == 0 {
        return Ok(value);
    }
    let divisor = 10_i128
        .checked_pow(drop_digits)
        .ok_or(AmountError::Overflow {
            precision: BASIS_PRECISION,
        })?;
    let mantissa = value
        .mantissa()
        .checked_div(divisor)
        .ok_or(AmountError::Overflow {
            precision: BASIS_PRECISION,
        })?;
    Decimal::try_from_i128_with_scale(mantissa, scale)
}

fn trunc_amount(value: Decimal) -> Result<Amount, AmountError> {
    let truncated = trunc_scale(value, u32::from(BASIS_PRECISION))?;
    Amount::new(truncated, BASIS_PRECISION)
}

fn ceil_amount(value: Decimal) -> Result<Amount, AmountError> {
    let truncated = trunc_scale(value, u32::from(BASIS_PRECISION))?;
    let rounded = if truncated < value {
        checked_add(truncated, Decimal::new(1, u32::from(BASIS_PRECISION)))?
    } else {
        truncated
    };
    Amount::new(rounded, BASIS_PRECISION)
}

fn trunc_nonzero(value: Decimal) -> Result<Option<Amount>, AmountError> {
    let amount = trunc_amount(value)?;
    Ok((!amount.value().is_zero()).then_some(amount))
}
