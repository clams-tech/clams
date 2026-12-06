#![doc = r" Reading, ordering and deduplicating journal page candidates."]

use super::{Candidate, JournalPageOrder, StorageError, Value, map_sql_error, params_from_iter};

pub(super) const CANDIDATE_COLUMNS: &str = "j.journal_id,j.timestamp_seconds,j.timestamp_nanos,j.kind,j.row_count,j.canonical_entity_id,j.journal_key,j.canonical_kind,j.memo,j.label,j.payment_hash,j.counterparty_address";

pub(super) fn read_candidates(
    view: &crate::SqliteReadView,
    sql: &str,
    values: &[Value],
    operation: &'static str,
) -> Result<Vec<Candidate>, StorageError> {
    let owned_sql;
    let query_sql = if sql.contains("effective_adjustments") {
        owned_sql = format!(
            "WITH RECURSIVE {} {sql}",
            crate::read::transfer_links::adjustments_cte(
                view.transfer_links()?,
                view.custody_overlays()?
            )
        );
        owned_sql.as_str()
    } else {
        sql
    };
    let mut statement = view
        .connection
        .prepare_cached(query_sql)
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
                key: row.get(6)?,
                canonical_kind: row.get(7)?,
                seconds: row.get(1)?,
                nanos: row.get(2)?,
                kind: row.get(3)?,
                rows: row.get(4)?,
                details: clams_journal::JournalSourceDetails {
                    memo: row.get(8)?,
                    label: row.get(9)?,
                    payment_hash: row.get(10)?,
                    counterparty_address: row.get(11)?,
                },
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
