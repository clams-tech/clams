#![doc = "Resolves the owned Bitcoin position and values remaining holdings from the local rate cache."]

use clams_ledger::{Amount, Revision, Timestamp};
use clams_lots::{EvidenceRef, PolicySchedule, fiat_value};
use clams_rates::{CurrencyPair, FiatCode, UtcHour};
use clams_reports::holdings::{
    HoldingsContext, HoldingsLimits, HoldingsReport, HoldingsRowSelection, HoldingsSnapshotInput,
    HoldingsValuation, build_holdings_report_from_snapshot_with_rows,
};
use clams_storage_sqlite::api::{PublishedGeneration, journal::JournalReadLimits};

use super::folded::snapshot;
use super::realized_gains::snapshots::PolicySnapshotRequest;
use super::{LotsError, rate_price, rate_reference};
use crate::{
    CancellationToken, EngineRead,
    rates::{RateLookup, RatesError},
};

#[doc = "Reads registered Bitcoin holdings in one fiat currency through an inclusive cutoff."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct HoldingsRequest {
    #[doc = "Currency whose registered native-fiat asset supplies the cost and value unit."]
    pub fiat: FiatCode,
    #[doc = "Gains policy schedule applied to disposals before the cutoff."]
    pub policy: PolicySchedule,
    #[doc = "Exact retained source network, or absent to select the only network present."]
    pub network: Option<String>,
    #[doc = "Inclusive report cutoff, also used for cached market pricing."]
    pub as_of: Timestamp,
    #[doc = "Per-page journal read bounds."]
    pub read_limits: JournalReadLimits,
    #[doc = r" Holdings output collection bounds."]
    pub limits: HoldingsLimits,
    #[doc = r" Which open-lot detail rows to materialize; defaults to all rows."]
    pub row_selection: HoldingsRowSelection,
    #[doc = r" Whether to sum remaining custody per connection."]
    pub breakdown: HoldingsBreakdown,
}

impl HoldingsRequest {
    #[doc = "Builds a holdings request with default read limits and omitted connection breakdown."]
    #[must_use]
    pub fn new(
        fiat: FiatCode,
        policy: PolicySchedule,
        as_of: Timestamp,
        limits: HoldingsLimits,
    ) -> Self {
        Self {
            fiat,
            policy,
            network: None,
            as_of,
            read_limits: JournalReadLimits::default(),
            limits,
            row_selection: HoldingsRowSelection::All,
            breakdown: HoldingsBreakdown::Omit,
        }
    }

    #[doc = "Restricts the holdings calculation to one exact source network."]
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

    #[doc = "Selects whether to retain all lot rows, summary only, or a bounded page."]
    #[must_use]
    pub const fn with_row_selection(mut self, row_selection: HoldingsRowSelection) -> Self {
        self.row_selection = row_selection;
        self
    }

    #[doc = "Sets whether remaining custody is aggregated per connection."]
    #[must_use]
    pub const fn with_breakdown(mut self, breakdown: HoldingsBreakdown) -> Self {
        self.breakdown = breakdown;
        self
    }
}

#[doc = r" Which per-connection view of remaining custody a holdings report carries."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldingsBreakdown {
    #[doc = r" Network totals and lots only."]
    Omit,
    #[doc = r" Also the custody each connection holds."]
    Connection,
}

#[doc = r" Holdings report bound to one journal generation and gains policy schedule."]
#[non_exhaustive]
#[derive(Debug)]
pub struct HoldingsReceipt {
    #[doc = "Reporting currency of cost basis and market value."]
    pub fiat: FiatCode,
    #[doc = "Gains policies the holdings were costed under."]
    pub policy: PolicySchedule,
    #[doc = "Cached market price classified without substituting stale or future rates."]
    pub market_rate: RateLookup,
    #[doc = r" Exact source network, or unscoped when no source network was retained."]
    pub network: String,
    #[doc = r" Pure read-only holdings projection."]
    pub report: HoldingsReport,
    #[doc = r" Journal generation the lots were folded from."]
    pub generation: PublishedGeneration,
    #[doc = r" Bitcoin spent that no earlier posting funded."]
    pub history_gaps: u64,
    #[doc = r" Total Bitcoin quantity across all history gaps (explains negative balance-sheet positions)."]
    pub history_gap_quantity: Amount,
    #[doc = r" Per-connection breakdown of history gaps."]
    pub history_gap_wallets: Vec<super::HistoryGapWallet>,
    #[doc = r" Root revision observed by the repeatable report view."]
    pub root_revision: Revision,
    #[doc = r" Remaining custody per connection; empty unless the request asked for it."]
    pub connections: Vec<super::ConnectionCustody>,
}

impl EngineRead<'_> {
    #[doc = r" Folds the active journal generation under the policy schedule and projects the remaining lots without mutation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = "Returns missing catalogue assets, invalid metadata, stale journals, invalid rate hours,"]
    #[doc = "read failures, exact valuation arithmetic errors or report bounds."]
    pub fn holdings(
        &self,
        request: &HoldingsRequest,
        cancellation: &CancellationToken,
    ) -> Result<HoldingsReceipt, LotsError> {
        let run = self.replay_policy_snapshots(
            &PolicySnapshotRequest {
                fiat: &request.fiat,
                policy: &request.policy,
                network: request.network.clone(),
                as_of: request.as_of,
                cutoffs: &[],
                read_limits: request.read_limits,
            },
            cancellation,
        )?;
        let order = run.policy.first().order();
        let context = HoldingsContext {
            as_of: request.as_of,
            snapshot: EvidenceRef::try_new(&snapshot(
                &run.folded.generation,
                order,
                &run.folded.network,
            ))?,
            coverage: run.coverage,
        };
        let pair = CurrencyPair::btc_to(request.fiat.clone());
        let hour =
            UtcHour::floor_unix_seconds(request.as_of.timestamp()).map_err(RatesError::from)?;
        let market_rate = self.exchange_rate(&pair, hour)?;
        let valuation = match &market_rate {
            RateLookup::Found(rate) => {
                let quantity = run.final_snapshot.totals.quantity;
                Some(HoldingsValuation {
                    scope: run.folded.scope.clone(),
                    quantity,
                    as_of: request.as_of,
                    snapshot: context.snapshot.clone(),
                    total: fiat_value(
                        quantity,
                        rate_price(rate)?,
                        run.folded.scope.basis_precision(),
                    )?,
                    evidence: rate_reference(&pair, rate)?,
                })
            }
            RateLookup::Stale { .. } | RateLookup::Missing => None,
        };
        let pending: Vec<_> = run.folded.inventory.pending_transfers().cloned().collect();
        let report = build_holdings_report_from_snapshot_with_rows(
            &HoldingsSnapshotInput {
                scope: &run.folded.scope,
                policy: order,
                origin: run.folded.inventory.origin(),
                cursor: run.folded.inventory.cursor(),
                snapshot: &run.final_snapshot,
                pending: &pending,
            },
            &context,
            valuation.as_ref(),
            request.limits,
            request.row_selection,
        )?;
        let connections = match request.breakdown {
            HoldingsBreakdown::Omit => Vec::new(),
            HoldingsBreakdown::Connection => super::custody::by_connection(report.custody())?,
        };
        let (history_gap_quantity, history_gap_wallets) =
            super::custody::gaps_by_connection(&run.folded.gaps)?;
        Ok(HoldingsReceipt {
            connections,
            fiat: request.fiat.clone(),
            policy: run.policy,
            market_rate,
            network: run.folded.network,
            report,
            generation: run.folded.generation,
            history_gaps: u64::try_from(run.folded.gaps.len()).unwrap_or(u64::MAX),
            history_gap_quantity,
            history_gap_wallets,
            root_revision: run.folded.root_revision,
        })
    }
}
