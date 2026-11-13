#![doc = "Captures economic inventory totals and coverage at inclusive calendar cutoffs."]

use clams_ledger::{DateTime, Utc};
use clams_lots::{LotFold, LotTotals};
use clams_reports::ReportCoverage;
use clams_storage_sqlite::api::PublishedGeneration;

use super::{LotsError, coverage};

pub(in crate::lots) struct InventoryCutoff {
    pub(in crate::lots) as_of: DateTime<Utc>,
    pub(in crate::lots) totals: LotTotals,
    pub(in crate::lots) coverage: ReportCoverage,
}

pub(super) fn capture(
    remaining: &mut &[DateTime<Utc>],
    output: &mut Vec<InventoryCutoff>,
    before: Option<DateTime<Utc>>,
    fold: &LotFold,
    generation: &PublishedGeneration,
    unknown: bool,
) -> Result<(), LotsError> {
    while let Some((cutoff, rest)) = remaining.split_first() {
        if before.is_some_and(|at| *cutoff >= at) {
            break;
        }
        output.push(InventoryCutoff {
            as_of: *cutoff,
            totals: fold.inventory().totals(),
            coverage: coverage(generation, fold.gaps(), unknown, Vec::new())?,
        });
        *remaining = rest;
    }
    Ok(())
}
