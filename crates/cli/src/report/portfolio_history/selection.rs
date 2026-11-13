#![doc = "Selects already-calculated portfolio amounts and their units for display."]

use clams_ledger::Amount;
use clams_rates::FiatCode;
use clams_reports::portfolio_history::{PortfolioPrice, PortfolioSample};

use crate::args::report::PortfolioMetric;

pub(super) fn metric_name(metric: PortfolioMetric) -> &'static str {
    match metric {
        PortfolioMetric::Value => "value",
        PortfolioMetric::Basis => "basis",
        PortfolioMetric::Quantity => "quantity",
    }
}

pub(super) fn unit(metric: PortfolioMetric, fiat: &FiatCode) -> &str {
    match metric {
        PortfolioMetric::Quantity => "sat",
        PortfolioMetric::Value | PortfolioMetric::Basis => fiat.as_str(),
    }
}

pub(super) fn amount(sample: &PortfolioSample, metric: PortfolioMetric) -> Option<Amount> {
    match metric {
        PortfolioMetric::Value => sample.value,
        PortfolioMetric::Basis => sample.basis,
        PortfolioMetric::Quantity => Some(sample.totals.quantity),
    }
}

pub(super) fn price_name(price: &PortfolioPrice) -> &'static str {
    match price {
        PortfolioPrice::Found { .. } => "found",
        PortfolioPrice::Stale { .. } => "stale",
        PortfolioPrice::Missing => "missing",
    }
}
