#![doc = "Plans only selected Liquid transaction units from bounded archive pages."]

use clams_journal::artifact::{DirtyUnits, UnitIssue};
use clams_storage_sqlite::{
    MAX_PAGE_ROWS, UNIT_KIND_LIQUID_TRANSACTION, api::archive::LiquidHistoryRow,
};
use elements::{Txid, hashes::Hash as _};

use super::candidate::{Accounting, Outcome};
use crate::{CancellationToken, ProjectionError, projection::PushJournal};

pub(super) fn page(
    accounting: &Accounting<'_>,
    rows: &[LiquidHistoryRow],
    sorter: &mut PushJournal<'_>,
    cancellation: &CancellationToken,
) -> Result<Vec<UnitIssue>, ProjectionError> {
    let mut issues = Vec::new();
    for row in rows {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        match accounting.prepare(*row)? {
            Outcome::Journal(journal, issue) => {
                sorter(*journal, None)?;
                issues.extend(issue);
            }
            Outcome::Review(issue) => issues.push(issue),
            Outcome::NoValue => {}
        }
    }
    Ok(issues)
}

pub(super) fn changed(
    accounting: &Accounting<'_>,
    dirty: &DirtyUnits,
    sorter: &mut PushJournal<'_>,
    cancellation: &CancellationToken,
) -> Result<Vec<UnitIssue>, ProjectionError> {
    let mut ids = Vec::new();
    let mut issues = Vec::new();
    for (kind, key) in &dirty.units {
        if *kind != UNIT_KIND_LIQUID_TRANSACTION {
            continue;
        }
        let text = std::str::from_utf8(key).map_err(ProjectionError::invalid_because(
            "Liquid dirty transaction identity is invalid",
        ))?;
        let txid: Txid = text.parse().map_err(ProjectionError::invalid_because(
            "Liquid dirty transaction identity is invalid",
        ))?;
        ids.push(txid.to_byte_array());
        if ids.len() == MAX_PAGE_ROWS {
            issues.extend(changed_page(accounting, &ids, sorter, cancellation)?);
            ids.clear();
        }
    }
    issues.extend(changed_page(accounting, &ids, sorter, cancellation)?);
    Ok(issues)
}

fn changed_page(
    accounting: &Accounting<'_>,
    ids: &[[u8; 32]],
    sorter: &mut PushJournal<'_>,
    cancellation: &CancellationToken,
) -> Result<Vec<UnitIssue>, ProjectionError> {
    let rows = accounting
        .read
        .view()
        .liquid_archive_selected(accounting.connection, ids)
        .map_err(ProjectionError::SourceStorage)?;
    page(accounting, &rows, sorter, cancellation)
}
