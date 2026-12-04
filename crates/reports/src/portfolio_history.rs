#![doc = "Pure scalar Bitcoin portfolio samples with explicit basis gaps and market prices."]

use clams_ledger::{Amount, Timestamp};
use clams_lots::{EvidenceRef, LotError, LotTotals, PoolScope, fiat_value};

use crate::{ReportCoverage, ReportStatus};

#[doc = "A cached market quote at the cutoff, retaining its original precision and source."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortfolioPrice {
    #[doc = "A quote covering the requested hour."]
    Found {
        #[doc = "Fiat units per BTC."]
        per_btc: Amount,
        #[doc = "Retained quote identity."]
        evidence: EvidenceRef,
    },
    #[doc = "An earlier quote, displayed without valuing inventory."]
    Stale {
        #[doc = "Fiat units per BTC."]
        per_btc: Amount,
        #[doc = "Retained quote identity."]
        evidence: EvidenceRef,
        #[doc = "Hours since the retained quote."]
        age_hours: i64,
    },
    #[doc = "No quote at or before the cutoff."]
    Missing,
}

#[doc = "Scalar inventory captured by the lot fold at one inclusive cutoff."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortfolioSampleInput {
    #[doc = "Requested UTC cutoff."]
    pub as_of: Timestamp,
    #[doc = "Economic quantity, known basis subtotal and unknown-basis quantity."]
    pub totals: LotTotals,
    #[doc = "Source coverage and accounting gaps at this cutoff."]
    pub coverage: ReportCoverage,
    #[doc = "Cached price classified by the caller."]
    pub price: PortfolioPrice,
}

#[doc = "One inventory sample with exact basis and fiat value when available."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortfolioSample {
    #[doc = "Inclusive UTC cutoff."]
    pub as_of: Timestamp,
    #[doc = "Economic inventory and its known and unknown basis components."]
    pub totals: LotTotals,
    #[doc = "Supporting source coverage and accounting gaps."]
    pub coverage: ReportCoverage,
    #[doc = "Cached market quote classification."]
    pub price: PortfolioPrice,
    #[doc = "Total acquisition basis, absent when any quantity has unknown basis."]
    pub basis: Option<Amount>,
    #[doc = "Fiat market value, present only with a current quote."]
    pub value: Option<Amount>,
}

impl PortfolioSample {
    #[doc = "History completeness, independent of market price availability."]
    #[must_use]
    pub fn status(&self) -> ReportStatus {
        self.coverage.status()
    }
}

#[doc = "Scalar calendar samples for one economic owner pool."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortfolioHistoryReport {
    #[doc = "Asset identities and basis precision shared by all samples."]
    pub scope: PoolScope,
    #[doc = "Samples in the caller's calendar order."]
    pub samples: Vec<PortfolioSample>,
}

#[doc = "Values captured totals without replaying journals or looking up prices."]
#[doc = "Unknown basis does not prevent market value; stale or missing prices never value inventory."]
#[doc = "# Errors"]
#[doc = "Returns exact valuation arithmetic or precision failures."]
pub fn build_portfolio_history_report(
    scope: &PoolScope,
    samples: Vec<PortfolioSampleInput>,
) -> Result<PortfolioHistoryReport, LotError> {
    let samples = samples
        .into_iter()
        .map(|input| {
            let basis = input
                .totals
                .unknown_basis_quantity
                .value()
                .is_zero()
                .then_some(input.totals.known_basis);
            let value = match &input.price {
                PortfolioPrice::Found { per_btc, .. } => Some(fiat_value(
                    input.totals.quantity,
                    per_btc.value(),
                    scope.basis_precision(),
                )?),
                PortfolioPrice::Stale { .. } | PortfolioPrice::Missing => None,
            };
            Ok(PortfolioSample {
                as_of: input.as_of,
                totals: input.totals,
                coverage: input.coverage,
                price: input.price,
                basis,
                value,
            })
        })
        .collect::<Result<Vec<_>, LotError>>()?;
    Ok(PortfolioHistoryReport {
        scope: scope.clone(),
        samples,
    })
}
