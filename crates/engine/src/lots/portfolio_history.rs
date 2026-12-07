#![doc = "Samples one Bitcoin lot fold and values each cutoff from locally cached market quotes."]

mod price;

use clams_ledger::{Amount, Revision, Timestamp};
use clams_lots::{EventKey, InventoryOrigin, PolicySchedule};
use clams_rates::{CurrencyPair, FiatCode, UtcHour};
use clams_reports::{
    balance_history::{CalendarInterval, SampleSchedule},
    portfolio_history::{
        PortfolioHistoryReport, PortfolioSampleInput, build_portfolio_history_report,
    },
};
use clams_storage_sqlite::api::{PublishedGeneration, journal::JournalReadLimits};

use super::realized_gains::snapshots::{
    PolicySnapshotMultiRequest, PolicySnapshotRequest, PolicySnapshotRun,
};
use super::{LotsError, check_cancelled};
use crate::{CancellationToken, EngineRead, rates::RatesError};

#[doc = "Calendar and pool selection for one network's Bitcoin portfolio history."]
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct PortfolioHistoryRequest {
    #[doc = "Registered currency for acquisition basis and market prices."]
    pub fiat: FiatCode,
    #[doc = "Gains policy schedule applied across the supporting history."]
    pub policy: PolicySchedule,
    #[doc = "Source network, required when more than one is retained."]
    pub network: Option<String>,
    #[doc = "First inclusive sample; earlier supporting history contributes."]
    pub from: Timestamp,
    #[doc = "Final inclusive sample."]
    pub to: Timestamp,
    #[doc = "Fixed offset for calendar boundaries."]
    pub timezone: clams_ledger::Zone,
    #[doc = "Day, Monday week or month boundaries."]
    pub interval: CalendarInterval,
    #[doc = "Whole-journal page size for source reads."]
    pub read_limits: JournalReadLimits,
    #[doc = "Maximum requested calendar cutoffs."]
    pub max_samples: usize,
}

impl PortfolioHistoryRequest {
    #[doc = "Builds a portfolio-history request using default per-page journal read limits."]
    #[must_use]
    pub fn new(
        fiat: FiatCode,
        policy: PolicySchedule,
        from: Timestamp,
        to: Timestamp,
        timezone: clams_ledger::Zone,
        interval: CalendarInterval,
        max_samples: usize,
    ) -> Self {
        Self {
            fiat,
            policy,
            network: None,
            from,
            to,
            timezone,
            interval,
            read_limits: JournalReadLimits::default(),
            max_samples,
        }
    }

    #[doc = "Restricts portfolio history to one exact source network."]
    #[must_use]
    pub fn with_network(mut self, network: Option<String>) -> Self {
        self.network = network;
        self
    }

    #[doc = "Overrides the per-page journal read bounds."]
    #[must_use]
    pub fn with_read_limits(mut self, read_limits: JournalReadLimits) -> Self {
        self.read_limits = read_limits;
        self
    }
}

#[doc = "One network's portfolio samples and their shared source boundary."]
#[non_exhaustive]
#[derive(Debug)]
pub struct PortfolioHistoryReceipt {
    #[doc = "Selected source network."]
    pub network: String,
    #[doc = "Reporting fiat currency."]
    pub fiat: FiatCode,
    #[doc = "Gains policy schedule applied across the supporting history."]
    pub policy: PolicySchedule,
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
    #[doc = "Bitcoin spent that no earlier posting funded."]
    pub history_gaps: u64,
    #[doc = "Total Bitcoin quantity across all history gaps (explains balance-sheet divergence)."]
    pub history_gap_quantity: Amount,
    #[doc = "Per-connection breakdown of history gaps."]
    pub history_gap_wallets: Vec<super::HistoryGapWallet>,
}

impl EngineRead<'_> {
    #[doc = "Folds supporting history once under the policy schedule, capturing totals after every journal tied at a cutoff."]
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
        let run = self.replay_policy_snapshots(
            &PolicySnapshotRequest {
                fiat: &request.fiat,
                policy: &request.policy,
                network: request.network.clone(),
                as_of: request.to,
                cutoffs: schedule.cutoffs(),
                read_limits: request.read_limits,
            },
            cancellation,
        )?;
        self.build_portfolio_receipt(&request.fiat, &hours, run, cancellation)
    }

    #[doc = "Folds supporting history once across all requested `fiats` for one network."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns calendar, source, cancellation, pricing-hour or exact arithmetic failures."]
    pub fn portfolio_history_multi(
        &self,
        request: &PortfolioHistoryRequest,
        fiats: &[FiatCode],
        cancellation: &CancellationToken,
    ) -> Result<Vec<PortfolioHistoryReceipt>, LotsError> {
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
        let runs = self.replay_policy_snapshots_multi(
            &PolicySnapshotMultiRequest {
                fiats,
                policy: &request.policy,
                network: request.network.clone(),
                as_of: request.to,
                cutoffs: schedule.cutoffs(),
                read_limits: request.read_limits,
            },
            cancellation,
        )?;
        fiats
            .iter()
            .zip(runs)
            .map(|(fiat, run)| self.build_portfolio_receipt(fiat, &hours, run, cancellation))
            .collect()
    }

    fn build_portfolio_receipt(
        &self,
        fiat: &FiatCode,
        hours: &[UtcHour],
        run: PolicySnapshotRun,
        cancellation: &CancellationToken,
    ) -> Result<PortfolioHistoryReceipt, LotsError> {
        let pair = CurrencyPair::btc_to(fiat.clone());
        let mut samples = Vec::with_capacity(run.cutoffs.len());
        for (cutoff, &hour) in run.cutoffs.into_iter().zip(hours) {
            check_cancelled(cancellation)?;
            samples.push(PortfolioSampleInput {
                as_of: cutoff.as_of,
                totals: cutoff.totals,
                coverage: cutoff.coverage,
                price: price::input(&pair, self.exchange_rate(&pair, hour)?)?,
            });
        }
        let report = build_portfolio_history_report(&run.folded.scope, samples)?;
        check_cancelled(cancellation)?;
        let (history_gap_quantity, history_gap_wallets) =
            super::custody::gaps_by_connection(&run.folded.gaps)?;
        Ok(PortfolioHistoryReceipt {
            network: run.folded.network,
            fiat: fiat.clone(),
            policy: run.policy,
            origin: run.folded.inventory.origin().clone(),
            report,
            generation: run.folded.generation,
            root_revision: run.folded.root_revision,
            through: run.folded.inventory.cursor().cloned(),
            history_gaps: u64::try_from(run.folded.gaps.len()).unwrap_or(u64::MAX),
            history_gap_quantity,
            history_gap_wallets,
        })
    }
}
