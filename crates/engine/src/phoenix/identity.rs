#![doc = r" Pure Phoenix source identity and within-file conflict planning."]

use super::{PhoenixImportError, prepare::row_binding};
use clams_core::phoenix::PhoenixStatementContext;
use clams_source::phoenix::PhoenixRow;
use std::collections::{BTreeMap, BTreeSet};

#[doc = r" Returns a canonical Phoenix UUID, separate from row and archive hashes."]
pub(crate) fn canonical_source_id(row: &PhoenixRow) -> Option<&str> {
    row.mapped_id
        .as_deref()
        .or(row.evidence.id.as_deref())
        .filter(|value| {
            clams_ledger::Uuid::parse_str(value).map(|id| id.to_string()) == Ok((*value).to_owned())
        })
}

#[doc = r" Returns the wallet-scoped native UUID identity, independent of payment kind."]
pub(crate) fn event_id(context: &PhoenixStatementContext, row: &PhoenixRow) -> Option<String> {
    let source_id = canonical_source_id(row)?;
    Some(clams_source::phoenix::statement_event_id(
        context.owned_connection,
        source_id,
    ))
}

#[doc = r" Plans all canonical event keys quarantined by conflicting rows in one file."]
#[doc = r""]
#[doc = r" Repeated UUID rows must retain one event kind and identical known semantics."]
#[doc = r" Invalid UUIDs remain archive-local reviews and do not enter this planner."]
pub(crate) fn conflicts<'a>(
    context: &PhoenixStatementContext,
    rows: impl IntoIterator<Item = &'a PhoenixRow>,
) -> Result<BTreeSet<String>, PhoenixImportError> {
    let mut first = BTreeMap::<&str, String>::new();
    let mut conflicts = BTreeSet::new();
    for row in rows {
        let Some(source_id) = canonical_source_id(row) else {
            continue;
        };
        let current = event_id(context, row).ok_or(PhoenixImportError::Invalid(
            "canonical Phoenix UUID has no event key",
        ))?;
        let binding = row_binding(row)?;
        match first.get(source_id) {
            Some(prior_binding) if prior_binding != &binding => {
                conflicts.insert(current);
            }
            Some(_) => {}
            None => {
                first.insert(source_id, binding);
            }
        }
    }
    Ok(conflicts)
}

