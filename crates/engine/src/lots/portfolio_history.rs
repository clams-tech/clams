#![doc = "Samples one Bitcoin lot fold and values each cutoff from locally cached market quotes."]

mod price;

use chrono::FixedOffset;
use clams_ledger::{DateTime, Revision, Utc};
use clams_lots::{EventKey, InventoryOrigin, SelectionPolicy};
use clams_rates::{CurrencyPair, FiatCode, UtcHour};
use clams_reports::{
    balance_history::{CalendarInterval, SampleSchedule},
    portfolio_history::{
        PortfolioHistoryReport, PortfolioSampleInput, build_portfolio_history_report,
    },
};
use clams_storage_sqlite::api::{PublishedGeneration, journal::JournalReadLimits};

use super::{LotsError, LotsRequest, check_cancelled};
use crate::{CancellationToken, EngineRead, rates::RatesError};

#[doc = "Calendar and pool selection for one network's Bitcoin portfolio history."]
#[derive(Debug, Clone)]
pub struct PortfolioHistoryRequest {
    #[doc = "Registered currency for acquisition basis and market prices."]
    pub fiat: FiatCode,
    #[doc = "Economic lot selection policy."]
    pub method: SelectionPolicy,
    #[doc = "Source network, required when more than one is retained."]
    pub network: Option<String>,
    #[doc = "First inclusive sample; earlier supporting history contributes."]
    pub from: DateTime<Utc>,
    #[doc = "Final inclusive sample."]
    pub to: DateTime<Utc>,
    #[doc = "Fixed offset for calendar boundaries."]
    pub timezone: FixedOffset,
    #[doc = "Day, Monday week or month boundaries."]
    pub interval: CalendarInterval,
    #[doc = "Whole-journal page size for source reads."]
    pub read_limits: JournalReadLimits,
    #[doc = "Maximum requested calendar cutoffs."]
    pub max_samples: usize,
}

#[doc = "One network's portfolio samples and their shared source boundary."]
#[derive(Debug)]
pub struct PortfolioHistoryReceipt {
    #[doc = "Selected source network."]
    pub network: String,
    #[doc = "Reporting fiat currency."]
    pub fiat: FiatCode,
    #[doc = "Economic lot selection policy."]
    pub method: SelectionPolicy,
    #[doc = "Starting inventory assertion."]
    pub origin: InventoryOrigin,
    #[doc = "Economic quantities, basis and market values at each cutoff."]
    pub report: PortfolioHistoryReport,
    #[doc = "Journal generation supplying every sample."]
    pub generation: PublishedGeneration,
    #[doc = "Root revision supplying accounting decisions and metadata."]
    pub root_revision: Revision,
    #[doc = "Last lot event applied through the final cutoff, absent before activity."]
    pub through: Option<EventKey>,
}

impl EngineRead<'_> {
    #[doc = "Folds supporting history once, capturing totals after every journal tied at a cutoff."]
    #[doc = "Unknown transfers and basis gaps preserve quantity and partial coverage. Prices are local;"]
    #[doc = "the read never mutates the book."]
    #[doc = "# Errors"]
    #[doc = "Returns calendar, source, cancellation, pricing-hour or exact arithmetic failures."]
    pub fn portfolio_history(
        &self,
        request: &PortfolioHistoryRequest,
        cancellation: &CancellationToken,
    ) -> Result<PortfolioHistoryReceipt, LotsError> {
        check_cancelled(cancellation)?;
        let schedule = SampleSchedule::try_new(
            request.from,
            request.to,
            &request.timezone,
            request.interval,
            request.max_samples,
        )?;
        let hours = schedule
            .cutoffs()
            .iter()
            .map(|cutoff| UtcHour::floor_unix_seconds(cutoff.timestamp()).map_err(RatesError::from))
            .collect::<Result<Vec<_>, _>>()?;
        let lots = LotsRequest::registered(
            self,
            &request.fiat,
            request.method,
            request.network.clone(),
            Some(request.to),
            request.read_limits,
        )?;
        let folded = self.fold_lots(&lots, schedule.cutoffs(), cancellation)?;
        let pair = CurrencyPair::btc_to(request.fiat.clone());
        let mut samples = Vec::with_capacity(folded.cutoffs.len());
        for (cutoff, hour) in folded.cutoffs.into_iter().zip(hours) {
            check_cancelled(cancellation)?;
            samples.push(PortfolioSampleInput {
                as_of: cutoff.as_of,
                totals: cutoff.totals,
                coverage: cutoff.coverage,
                price: price::input(&pair, self.exchange_rate(&pair, hour)?)?,
            });
        }
        let report = build_portfolio_history_report(&folded.scope, samples)?;
        check_cancelled(cancellation)?;
        Ok(PortfolioHistoryReceipt {
            network: folded.network,
            fiat: request.fiat.clone(),
            method: request.method,
            origin: folded.inventory.origin().clone(),
            report,
            generation: folded.generation,
            root_revision: folded.root_revision,
            through: folded.inventory.cursor().cloned(),
        })
    }
}
