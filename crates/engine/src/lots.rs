#![doc = r" Report-time Bitcoin lots: the active journal generation's owned-account postings folded under a chosen selection method."]

mod custody;
mod cutover_allocations;
mod designations;
mod folded;
mod holdings;
mod lightning;
pub(crate) mod manual;
mod network;
mod pegs;
mod portfolio_history;
mod postings;
mod rate_cache;
mod realized_gains;
mod types;

pub use custody::{ConnectionCustody, HistoryGapWallet};
pub use designations::{LotDesignationHealth, LotDesignationStatus};
pub use holdings::{HoldingsBreakdown, HoldingsReceipt, HoldingsRequest};
pub use portfolio_history::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
pub use realized_gains::{
    DesignationUnused, DisposalRate, PeriodInventorySummary, RealizedGainsAcquisition,
    RealizedGainsCsvNetwork, RealizedGainsCsvReceipt, RealizedGainsCsvRequest, RealizedGainsError,
    RealizedGainsReceipt, RealizedGainsRequest, RealizedGainsRow, RealizedGainsSource, RowStatus,
    UnusedDesignation,
};
pub use types::LotsError;
use types::LotsRequest;

#[doc = "Minor-unit precision of fiat cost basis, proceeds and valuations in every lot report."]
const BASIS_PRECISION: u8 = 2;

pub(super) fn rate_price(
    rate: &clams_rates::Rate,
) -> Result<clams_ledger::Decimal, clams_ledger::AmountError> {
    let price = rate.price();
    clams_ledger::Decimal::try_from_i128_with_scale(price.mantissa(), price.scale())
}

#[doc = "Retained identity of a locally stored rate used for exact valuation."]
fn rate_reference(
    pair: &clams_rates::CurrencyPair,
    rate: &clams_rates::Rate,
) -> Result<clams_lots::EvidenceRef, clams_lots::LotError> {
    clams_lots::EvidenceRef::try_new(&format!(
        "rate:{pair}:{}:{}:{}",
        rate.at().unix_seconds(),
        rate.source().as_str(),
        rate.granularity().as_str(),
    ))
}

fn check_cancelled(cancellation: &crate::CancellationToken) -> Result<(), LotsError> {
    if cancellation.is_cancelled() {
        Err(LotsError::Cancelled)
    } else {
        Ok(())
    }
}
