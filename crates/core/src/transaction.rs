#![doc = r" Pure transaction routing using retained read-only CLN/LND API observations."]
#![doc = r""]
#![doc = r" Native channel records establish candidates, not complete protocol economics."]
#![doc = r" Funding and closing candidates therefore require structured review. Only an"]
#![doc = r" eligible ordinary group reaches the existing Bitcoin accounting processor."]

mod active;
pub use active::ActiveChainSelectionError;
mod preparation;
pub use preparation::*;
mod funding;
pub use funding::*;
mod closing;
pub use closing::*;
mod types;
pub use types::*;
mod bounds;
mod classify;
mod debug;
mod retain;
mod validation;

use clams_journal::rules::AccountRules;
use clams_ledger::AssetId;

use crate::bitcoin::processing::{
    BitcoinGroupPreparation, BitcoinGroupRequest, map_prepared_bitcoin_group, prepare_bitcoin_group,
};

pub(crate) enum TransactionRouteDisposition {
    Ordinary(Box<BitcoinGroupPreparation>),
    NeedsReview(Vec<TransactionReview>),
}

impl TransactionRouteDisposition {
    fn apply(self, rules: &AccountRules) -> TransactionDisposition {
        match self {
            Self::Ordinary(group) => TransactionDisposition::Ordinary(Box::new(
                map_prepared_bitcoin_group(*group, rules),
            )),
            Self::NeedsReview(reviews) => TransactionDisposition::NeedsReview(reviews),
        }
    }
}

#[doc = r" Routes one bounded transaction atomically to ordinary accounting or review."]
#[doc = r""]
#[doc = r" This performs no sync, persistence or protocol reconstruction. The"]
#[doc = r" caller must retain the full input archive, ownership claims and accounting"]
#[doc = r" rules. A complete channel index is an explicit snapshot assertion, not a"]
#[doc = r" conclusion drawn from a latest-state RPC response."]
#[must_use]
pub fn process_transaction(
    request: &TransactionRequest<'_>,
    asset: AssetId,
    rules: &AccountRules,
    limits: TransactionProcessingLimits,
) -> TransactionDisposition {
    prepare_transaction_route(request, asset, limits).apply(rules)
}

pub(crate) fn prepare_transaction_route(
    request: &TransactionRequest<'_>,
    asset: AssetId,
    limits: TransactionProcessingLimits,
) -> TransactionRouteDisposition {
    let mut reviews = Vec::new();
    if let Err(review) = bounds::check(request, limits) {
        reviews.push(review);
    } else {
        let inputs = retain::inputs(request, limits);
        classify::classify(request, &inputs, limits, &mut reviews);
    }
    reviews.sort_unstable();
    reviews.dedup();
    if reviews.is_empty() {
        TransactionRouteDisposition::Ordinary(Box::new(prepare_bitcoin_group(
            request.scope,
            BitcoinGroupRequest::new(
                request.txid,
                request.observations,
                request.ownership,
                request.prevouts,
                request.spends,
            ),
            asset,
            limits.bitcoin,
        )))
    } else {
        TransactionRouteDisposition::NeedsReview(reviews)
    }
}
