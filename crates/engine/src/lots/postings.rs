#![doc = "Extracts selected native lot postings and what the journal settles in the basis asset or a fixed-quote pegged asset."]

use clams_ledger::{Amount, AmountError, AssetId, Decimal, EntrySide, JournalGroup, PostingRole};
use clams_lots::{JournalInput, PostingInput};
use clams_rates::CurrencyPair;
use clams_storage_sqlite::api::event_metadata::{EventBtcFiatOverride, EventMetadata};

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
    let (settled, proceeds) = settled_values(journal, request)?;
    let price = if metadata.btc_fiat_override.is_some() {
        matching_rate(metadata, &CurrencyPair::btc_to(request.fiat.clone())).map(|value| value.rate)
    } else {
        None
    };
    Ok(Some(JournalInput {
        id: journal.id().as_str().to_owned(),
        at: journal.timestamp(),
        price_override: price,
        fee_price: price,
        postings,
        settled,
        proceeds,
    }))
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

fn settled_values(
    journal: &JournalGroup,
    request: &LotsRequest,
) -> Result<(Option<Amount>, Option<Amount>), AmountError> {
    let mut total_credits = Decimal::ZERO;
    let mut total_fees = Decimal::ZERO;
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
        let credits = totals
            .credits()
            .value()
            .checked_mul(rate)
            .ok_or(AmountError::Overflow {
                precision: BASIS_PRECISION,
            })?;
        total_credits = total_credits
            .checked_add(credits)
            .ok_or(AmountError::Overflow {
                precision: BASIS_PRECISION,
            })?;
        for posting in journal.postings().iter().filter(|posting| {
            posting.asset_id() == totals.asset_id()
                && posting.role() == PostingRole::Fee
                && posting.side() == EntrySide::Debit
        }) {
            let fee = posting
                .amount()
                .value()
                .checked_mul(rate)
                .ok_or(AmountError::Overflow {
                    precision: BASIS_PRECISION,
                })?;
            total_fees = total_fees.checked_add(fee).ok_or(AmountError::Overflow {
                precision: BASIS_PRECISION,
            })?;
        }
    }
    if !matched {
        return Ok((None, None));
    }
    let settled = trunc_basis(total_credits)?;
    let net_raw = total_credits
        .checked_sub(total_fees)
        .ok_or(AmountError::Underflow)?;
    if net_raw.is_sign_negative() {
        return Err(AmountError::Underflow);
    }
    let proceeds = trunc_basis(net_raw)?;
    Ok((settled, proceeds))
}

fn settlement_rate(asset_id: AssetId, precision: u8, request: &LotsRequest) -> Option<Decimal> {
    if asset_id == request.basis_asset {
        return (precision == BASIS_PRECISION).then_some(Decimal::ONE);
    }
    request.fixed_quotes.get(&asset_id).copied()
}

fn trunc_basis(value: Decimal) -> Result<Option<Amount>, AmountError> {
    let truncated = value.trunc_with_scale(u32::from(BASIS_PRECISION));
    let amount = Amount::new(truncated, BASIS_PRECISION)?;
    Ok((!amount.value().is_zero()).then_some(amount))
}
