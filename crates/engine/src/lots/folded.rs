#![doc = "The fold of one journal generation into lots under one selection method."]

use clams_journal::artifact::ArtifactCoverage;
use std::collections::BTreeSet;

use clams_ledger::{AssetId, DateTime, Utc};
use clams_ledger::{JournalId, Revision};
use clams_lots::{
    Disposed, EvidenceRef, Gap, Inventory, InventoryLimits, LotFold, PoolId, PoolScope,
    SelectionPolicy, Valuation,
};
use clams_rates::{CurrencyPair, UtcHour};
use clams_reports::{InputCoverage, ReportCoverage, ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::PublishedGeneration;
use clams_storage_sqlite::api::journal::JournalReportQuery;

use super::{BASIS_PRECISION, LotsError, LotsRequest, types::ValuationError};
use crate::{
    CancellationToken, EngineJournalRead, EngineRead, rates::RateLookup, rates::RatesError,
};

mod samples;

const POOL: &str = "owner";

#[doc = r" The fold of one journal generation under one method."]
pub(super) struct Folded {
    pub(super) cutoffs: Vec<samples::InventoryCutoff>,
    pub(super) network: String,
    pub(super) generation: PublishedGeneration,
    pub(super) root_revision: Revision,
    pub(super) scope: PoolScope,
    pub(super) disposals: Vec<Disposed>,
    pub(super) inventory: Inventory,
    pub(super) gaps: Vec<Gap>,
    pub(super) unpaired: BTreeSet<JournalId>,
    pub(super) coverage: ReportCoverage,
}

pub(super) fn snapshot(
    generation: &PublishedGeneration,
    method: SelectionPolicy,
    network: &str,
) -> String {
    format!(
        "lots:{}:{}:{network}",
        generation.generation.0,
        method.as_str()
    )
}

pub(super) fn scope(
    bitcoin: AssetId,
    basis: AssetId,
    network: &str,
) -> Result<PoolScope, LotsError> {
    Ok(PoolScope::try_new(
        PoolId::try_new(&format!("{POOL}:{network}"))?,
        bitcoin,
        basis,
        BASIS_PRECISION,
    )?)
}

impl EngineRead<'_> {
    pub(super) fn fold_lots(
        &self,
        request: &LotsRequest,
        mut cutoffs: &[DateTime<Utc>],
        cancellation: &CancellationToken,
    ) -> Result<Folded, LotsError> {
        let generation =
            crate::Engine::select_active_generation_from_read(self.view(), cancellation)?;
        let network = super::network::select(self, request)?;
        let scope = scope(network.asset, request.basis_asset, &network.label)?;
        let mut fold = LotFold::new(
            scope.clone(),
            request.method,
            EvidenceRef::try_new(&snapshot(&generation, request.method, &network.label))?,
            InventoryLimits::try_new(usize::MAX, usize::MAX, usize::MAX, usize::MAX)?,
        );
        let pair = CurrencyPair::btc_to(request.fiat.clone());
        let reader = EngineJournalRead::open(self, request.read_limits)?;
        let mut query = JournalReportQuery {
            time_to: request
                .as_of
                .and_then(|cutoff| cutoff.checked_add_signed(chrono::TimeDelta::nanoseconds(1))),
            asset_ids: network.assets.iter().copied().collect(),
            ..Default::default()
        };
        let mut manual = super::manual::ManualTransfers::load(
            self.view().transfer_links()?,
            &query,
            &network.label,
            &scope,
        )?;
        let pegs = super::pegs::PegValues::load(self, request)?;
        let retain_disposals = cutoffs.is_empty();
        let mut samples = Vec::new();
        let mut disposals = Vec::new();
        let mut unpaired = BTreeSet::new();
        loop {
            super::check_cancelled(cancellation)?;
            let page = reader.report_page(&query)?;
            for event in page.items {
                super::check_cancelled(cancellation)?;
                samples::capture(
                    &mut cutoffs,
                    &mut samples,
                    Some(event.journal.timestamp()),
                    &fold,
                    &generation,
                    !unpaired.is_empty() || !manual.unknown.is_empty(),
                )?;
                manual.apply(&event, &mut fold)?;
                let Some((mut input, unknown)) =
                    super::lightning::input(&reader, &event, request, &network, &manual)?
                else {
                    continue;
                };
                let unknown = unknown || pegs.apply(&event, &mut input);
                if unknown {
                    unpaired.insert(event.journal.id().clone());
                }
                let applied = fold.apply(&input, || {
                    if unknown {
                        return Ok(Valuation::Unknown(reference("unresolved-transfer")?));
                    }
                    self.acquisition_valuation(&pair, input.at)
                })?;
                if retain_disposals {
                    disposals.extend(applied);
                }
            }
            query.after = page.next;
            if query.after.is_none() {
                break;
            }
        }
        samples::capture(
            &mut cutoffs,
            &mut samples,
            None,
            &fold,
            &generation,
            !unpaired.is_empty() || !manual.unknown.is_empty(),
        )?;
        let gaps = fold.gaps().to_vec();
        unpaired.extend(manual.unknown.iter().cloned());
        Ok(Folded {
            coverage: coverage(&generation, &gaps, !unpaired.is_empty(), manual.issues()?)?,
            cutoffs: samples,
            network: network.label,
            root_revision: self.root_info()?.data_revision,
            generation,
            scope,
            disposals,
            inventory: fold.inventory().clone(),
            gaps,
            unpaired,
        })
    }

    fn acquisition_valuation(
        &self,
        pair: &CurrencyPair,
        at: DateTime<Utc>,
    ) -> Result<Valuation, ValuationError> {
        let hour = UtcHour::floor_unix_seconds(at.timestamp()).map_err(RatesError::from)?;
        Ok(
            match self
                .exchange_rate(pair, hour)
                .map_err(ValuationError::from)?
            {
                RateLookup::Found(rate) => Valuation::Price(rate.price()),
                RateLookup::Stale { age_hours, .. } => Valuation::Unknown(reference(&format!(
                    "rate-stale:{pair}:{}:age-{age_hours}h",
                    hour.unix_seconds()
                ))?),
                RateLookup::Missing => Valuation::Unknown(reference(&format!(
                    "rate-missing:{pair}:{}",
                    hour.unix_seconds()
                ))?),
            },
        )
    }
}

fn reference(text: &str) -> Result<EvidenceRef, ValuationError> {
    Ok(EvidenceRef::try_new(text)?)
}

fn coverage(
    generation: &PublishedGeneration,
    gaps: &[Gap],
    unpaired: bool,
    mut issues: Vec<ReportIssue>,
) -> Result<ReportCoverage, LotsError> {
    let input = if generation.issue_count != 0 || unpaired {
        InputCoverage::Partial
    } else {
        match generation.coverage {
            ArtifactCoverage::Complete => InputCoverage::Complete,
            ArtifactCoverage::Partial => InputCoverage::Partial,
            ArtifactCoverage::Unknown => InputCoverage::Unknown,
        }
    };
    for gap in gaps {
        issues.push(ReportIssue::try_new(
            &gap.journal,
            ReportIssueKind::NeedsReview,
            "earlier acquisition history is missing",
        )?);
    }
    Ok(ReportCoverage::new(input, issues))
}

#[doc = r" Disposal legs of one generation and method, from a fresh fold."]
pub(super) struct Disposals {
    pub(super) assets: BTreeSet<AssetId>,
    pub(super) network: String,
    pub(super) generation: PublishedGeneration,
    pub(super) root_revision: Revision,
    pub(super) scope: PoolScope,
    pub(super) legs: Vec<Disposed>,
    pub(super) history_gaps: u64,
    pub(super) unpaired: BTreeSet<JournalId>,
    pub(super) coverage: ReportCoverage,
}

impl EngineRead<'_> {
    pub(super) fn lot_disposals(&self, request: &LotsRequest) -> Result<Disposals, LotsError> {
        let assets = super::network::select(self, request)?.assets;
        let folded = self.fold_lots(request, &[], &CancellationToken::default())?;
        Ok(Disposals {
            assets,
            network: folded.network,
            history_gaps: u64::try_from(folded.gaps.len()).unwrap_or(u64::MAX),
            legs: folded.disposals,
            unpaired: folded.unpaired,
            coverage: folded.coverage,
            root_revision: folded.root_revision,
            generation: folded.generation,
            scope: folded.scope,
        })
    }
}
