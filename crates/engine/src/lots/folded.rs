#![doc = "The fold of one journal generation into lots under one selection method."]

use clams_journal::artifact::ArtifactCoverage;
use std::collections::{BTreeSet, HashMap};

use clams_ledger::{AssetId, ConnectionId, JournalId, Revision};
use clams_lots::{EvidenceRef, Gap, Inventory, PoolId, PoolScope, SelectionPolicy, Valuation};
use clams_rates::{CurrencyPair, UtcHour};
use clams_reports::{InputCoverage, ReportCoverage, ReportIssue, ReportIssueKind};
use clams_source::EventId;
use clams_storage_sqlite::api::PublishedGeneration;

use super::{BASIS_PRECISION, LotsError, LotsRequest, rate_price, types::ValuationError};
use crate::rates::RateLookup;

mod carryover;
mod run;

pub(super) use run::FoldRun;

const POOL: &str = "owner";

#[doc = r" Compact per-journal source provenance captured while folding so realized-gains does not"]
#[doc = r" re-read producing journals from SQLite."]
pub(super) struct JournalSourceFacts {
    pub(super) event_id: EventId,
    pub(super) kind: String,
    pub(super) note: Option<String>,
    pub(super) tags: Vec<String>,
    pub(super) debit_connections: Vec<ConnectionId>,
    pub(super) credit_connections: Vec<ConnectionId>,
}

#[doc = r" The fold of one journal generation under one method."]
pub(super) struct Folded {
    pub(super) network: String,
    pub(super) generation: PublishedGeneration,
    pub(super) root_revision: Revision,
    pub(super) scope: PoolScope,
    pub(super) assets: BTreeSet<AssetId>,
    pub(super) inventory: Inventory,
    pub(super) gaps: Vec<Gap>,
    pub(super) coverage: ReportCoverage,
    pub(super) provenance: HashMap<JournalId, JournalSourceFacts>,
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

pub(super) fn valuation_from_lookup(
    pair: &CurrencyPair,
    hour: UtcHour,
    lookup: RateLookup,
) -> Result<Valuation, ValuationError> {
    Ok(match lookup {
        RateLookup::Found(rate) => Valuation::Price(rate_price(&rate)?),
        RateLookup::Stale { age_hours, .. } => Valuation::Unknown(reference(&format!(
            "rate-stale:{pair}:{}:age-{age_hours}h",
            hour.unix_seconds()
        ))?),
        RateLookup::Missing => Valuation::Unknown(reference(&format!(
            "rate-missing:{pair}:{}",
            hour.unix_seconds()
        ))?),
    })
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
