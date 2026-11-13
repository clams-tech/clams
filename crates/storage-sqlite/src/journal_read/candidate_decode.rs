#![doc = r" Reading, ordering and deduplicating journal page candidates."]

use super::{Candidate, JournalPageOrder, StorageError, Value, map_sql_error, params_from_iter};

pub(super) fn read_candidates(
    view: &crate::SqliteReadView,
    sql: &str,
    values: &[Value],
    operation: &'static str,
) -> Result<Vec<Candidate>, StorageError> {
    let sql = format!(
        "WITH RECURSIVE {} {sql}",
        crate::read::transfer_links::adjustments_cte(view.transfer_links()?)
    );
    let mut statement = view
        .connection
        .prepare(&sql)
        .map_err(|error| map_sql_error(operation, error))?;
    statement
        .query_map(params_from_iter(values), |row| {
            Ok(Candidate {
                id: row.get(0)?,
                event_id: clams_source::EventId::new(&row.get::<_, String>(5)?).map_err(
                    |error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            5,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    },
                )?,
                seconds: row.get(1)?,
                nanos: row.get(2)?,
                kind: row.get(3)?,
                rows: row.get(4)?,
            })
        })
        .map_err(|error| map_sql_error(operation, error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| map_sql_error(operation, error))
}

pub(super) fn sort_and_deduplicate_candidates(
    candidates: &mut Vec<Candidate>,
    order: JournalPageOrder,
) {
    candidates.sort_by(|left, right| {
        let ordering = (left.seconds, left.nanos, &left.kind, &left.id).cmp(&(
            right.seconds,
            right.nanos,
            &right.kind,
            &right.id,
        ));
        match order {
            JournalPageOrder::Ascending => ordering,
            JournalPageOrder::Descending => ordering.reverse(),
        }
    });
    candidates.dedup_by(|left, right| left.id == right.id);
}

pub(super) fn sort_and_deduplicate_report_candidates(candidates: &mut Vec<Candidate>) {
    candidates.sort_by(|left, right| {
        (left.seconds, left.nanos, &left.id).cmp(&(right.seconds, right.nanos, &right.id))
    });
    candidates.dedup_by(|left, right| left.id == right.id);
}

pub(super) fn validate_overlay(
    journal: &clams_ledger::JournalGroup,
    metadata: &crate::api::event_metadata::EventMetadata,
) -> Result<(), StorageError> {
    for adjustment in metadata.adjustments_for(journal.id()) {
        if !journal
            .postings()
            .iter()
            .any(|posting| posting.line_id() == &adjustment.line_id)
        {
            return Err(StorageError::Corruption(format!(
                "event metadata adjusts unknown line {} in {}",
                adjustment.line_id,
                journal.id()
            )));
        }
    }
    Ok(())
}
