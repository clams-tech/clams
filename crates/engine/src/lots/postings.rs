#![doc = "Extracts selected native lot postings and what the journal settles in the basis asset."]

use clams_ledger::{Amount, AmountError, AssetId, EntrySide, JournalGroup, PostingRole};
use clams_lots::{JournalInput, PostingInput};
use clams_rates::CurrencyPair;
use clams_storage_sqlite::api::event_metadata::{EventBtcFiatOverride, EventMetadata};

use super::{BASIS_PRECISION, LotsRequest};

#[doc = r" The journal's selected lot postings and fiat settlement, or `None` when the"]
#[doc = r" journal has no selected native asset posting."]
#[doc = r""]
#[doc = r" A basis-asset total is a purchase's cost, fees included, and a sale's proceeds net of"]
#[doc = r" basis-asset fee postings."]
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
    let settled = settled_cost(journal, request.basis_asset);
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
        proceeds: net_proceeds(journal, request.basis_asset, settled)?,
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

fn net_proceeds(
    journal: &JournalGroup,
    basis_asset: AssetId,
    settled: Option<Amount>,
) -> Result<Option<Amount>, AmountError> {
    let Some(settled) = settled else {
        return Ok(None);
    };
    let fees = journal
        .postings()
        .iter()
        .filter(|posting| {
            posting.asset_id() == basis_asset
                && posting.role() == PostingRole::Fee
                && posting.side() == EntrySide::Debit
        })
        .try_fold(Amount::zero(BASIS_PRECISION)?, |sum, posting| {
            sum.checked_add(posting.amount())
        })?;
    let net = settled.checked_sub(fees)?;
    Ok((!net.value().is_zero()).then_some(net))
}

fn settled_cost(journal: &JournalGroup, basis_asset: AssetId) -> Option<Amount> {
    journal
        .totals()
        .iter()
        .find(|totals| totals.asset_id() == basis_asset)
        .map(clams_ledger::AssetTotals::credits)
        .filter(|credits| credits.precision() == BASIS_PRECISION && !credits.value().is_zero())
}
