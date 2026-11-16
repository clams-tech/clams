#![doc = "The fold of one journal generation into lots under one selection method."]

use clams_journal::artifact::ArtifactCoverage;
use std::collections::BTreeSet;

use clams_ledger::Revision;
use clams_ledger::{AssetId, DateTime, Utc};
use clams_lots::{EvidenceRef, Gap, Inventory, PoolId, PoolScope, SelectionPolicy, Valuation};
use clams_rates::{CurrencyPair, UtcHour};
use clams_reports::{InputCoverage, ReportCoverage, ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::PublishedGeneration;

use super::{BASIS_PRECISION, LotsError, LotsRequest, types::ValuationError};
use crate::{CancellationToken, EngineRead, rates::RateLookup, rates::RatesError};

mod run;
mod samples;

pub(super) use run::FoldRun;

const POOL: &str = "owner";

#[doc = r" Whether a fold also hands out the lot events it applies."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Replay {
    #[doc = r" Nothing besides the inventory."]
    Inventory,
    #[doc = r" Also each page's lot events in causal order, for a gains ledger to settle."]
    Events,
}

#[doc = r" The fold of one journal generation under one method."]
pub(super) struct Folded {
    pub(super) cutoffs: Vec<samples::InventoryCutoff>,
    pub(super) network: String,
    pub(super) generation: PublishedGeneration,
    pub(super) root_revision: Revision,
    pub(super) scope: PoolScope,
    pub(super) assets: BTreeSet<AssetId>,
    pub(super) inventory: Inventory,
    pub(super) gaps: Vec<Gap>,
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
        cutoffs: &[DateTime<Utc>],
        cancellation: &CancellationToken,
    ) -> Result<Folded, LotsError> {
        FoldRun::start(self, request, cutoffs, cancellation, Replay::Inventory)?.finish()
    }

    pub(super) fn acquisition_valuation(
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
