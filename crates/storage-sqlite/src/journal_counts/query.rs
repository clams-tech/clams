#![doc = r" SQL construction for filtered journal counts."]

use super::{
    JournalPageQuery, Value, account_blob, asset_blob, connection_blob, normalize_event_note_search,
};
use crate::codec::next_placeholder;
use crate::journal_members::{MemberColumn, MemberWalk, member_driver, of_connection};

pub(super) fn matched_query(query: &JournalPageQuery) -> (String, String, Vec<Value>) {
    let mut clauses = Vec::new();
    let mut parameters = Vec::new();
    let driver = count_driver(query, &mut parameters, &mut clauses);
    if let Some(from) = query.time_from {
        let seconds = next_placeholder(parameters.len());
        let nanos = next_placeholder(seconds);
        parameters.push(Value::Integer(from.timestamp()));
        parameters.push(Value::Integer(i64::from(from.timestamp_subsec_nanos())));
        clauses.push(format!(
            "(j.timestamp_seconds,j.timestamp_nanos) >= (?{seconds},?{nanos})"
        ));
    }
    if let Some(to) = query.time_to {
        let seconds = next_placeholder(parameters.len());
        let nanos = next_placeholder(seconds);
        parameters.push(Value::Integer(to.timestamp()));
        parameters.push(Value::Integer(i64::from(to.timestamp_subsec_nanos())));
        clauses.push(format!(
            "(j.timestamp_seconds,j.timestamp_nanos) < (?{seconds},?{nanos})"
        ));
    }
    if let Some(kind) = &query.kind {
        parameters.push(Value::Text(kind.clone()));
        clauses.push(format!("j.kind=?{}", parameters.len()));
    }
    if let Some(connection_id) = query.connection_id.filter(|_| query.account_id.is_some()) {
        parameters.push(Value::Blob(connection_blob(connection_id).to_vec()));
        clauses.push(format!(
            "EXISTS(SELECT 1 FROM postings c \
             WHERE c.journal_key=j.journal_key AND {})",
            of_connection("c.instrument_key", &format!("?{}", parameters.len()))
        ));
    }
    if query.account_id.is_some() || query.connection_id.is_some() || query.asset_ids.len() != 1 {
        add_asset_predicate(&query.asset_ids, &mut parameters, &mut clauses);
    }
    let driven_tag =
        query.account_id.is_none() && query.connection_id.is_none() && query.asset_ids.is_empty();
    for tag in query.tags.iter().skip(usize::from(driven_tag)) {
        parameters.push(Value::Text(tag.clone()));
        clauses.push(format!(
            "EXISTS(SELECT 1 FROM main.event_metadata_tags t \
             WHERE t.event_id=j.canonical_entity_id AND t.tag=?{})",
            parameters.len()
        ));
    }
    if let Some(note) = &query.note_contains {
        parameters.push(Value::Text(normalize_event_note_search(note)));
        clauses.push(format!(
            "EXISTS(SELECT 1 FROM main.event_metadata m \
             WHERE m.event_id=j.canonical_entity_id \
               AND instr(m.note_search,?{})>0)",
            parameters.len()
        ));
    }
    if clauses.is_empty() {
        (driver, "1".to_owned(), parameters)
    } else {
        (driver, clauses.join(" AND "), parameters)
    }
}

pub(super) const fn is_unfiltered(query: &JournalPageQuery) -> bool {
    query.time_from.is_none()
        && query.time_to.is_none()
        && query.kind.is_none()
        && query.account_id.is_none()
        && query.connection_id.is_none()
        && query.asset_ids.is_empty()
        && query.tags.is_empty()
        && query.note_contains.is_none()
}

pub(super) fn add_asset_predicate(
    asset_ids: &[clams_ledger::AssetId],
    parameters: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) {
    if asset_ids.is_empty() {
        return;
    }
    let mut positions = Vec::with_capacity(asset_ids.len());
    for asset_id in asset_ids {
        parameters.push(Value::Blob(asset_blob(*asset_id).to_vec()));
        positions.push(format!("?{}", parameters.len()));
    }
    clauses.push(format!(
        "EXISTS(SELECT 1 FROM postings s \
         WHERE s.journal_key=j.journal_key AND s.asset_id IN ({}))",
        positions.join(",")
    ));
}

fn count_driver(
    query: &JournalPageQuery,
    parameters: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) -> String {
    if let Some(account_id) = query.account_id {
        parameters.push(Value::Blob(account_blob(account_id).to_vec()));
        let account_parameter = parameters.len();
        clauses.push(format!(
            "EXISTS(SELECT 1 FROM postings p \
             LEFT JOIN effective_adjustments a \
               ON a.journal_id=j.journal_id AND a.event_id=j.canonical_entity_id \
              AND a.line_id=(SELECT l.line_id FROM posting_lines l WHERE l.line_key=p.line_key) \
             WHERE p.journal_key=j.journal_key \
               AND COALESCE(a.account_id,p.account_id)=?{account_parameter})"
        ));
        format!(
            "(SELECT a.journal_key FROM postings a \
               WHERE a.account_id=?{account_parameter} \
             UNION \
             SELECT j2.journal_key FROM effective_adjustments x \
               CROSS JOIN journals j2 ON j2.journal_id=x.journal_id AND j2.canonical_entity_id=x.event_id \
               CROSS JOIN posting_lines l2 ON l2.line_id=x.line_id \
               CROSS JOIN postings p2 \
                 ON p2.journal_key=j2.journal_key AND p2.line_key=l2.line_key \
               WHERE x.account_id=?{account_parameter}) d \
             JOIN journals j ON j.journal_key=d.journal_key"
        )
    } else if let Some(connection_id) = query.connection_id {
        member_driver(
            MemberColumn::Connection,
            connection_blob(connection_id),
            MemberWalk::Postings,
            parameters,
        )
    } else if let [asset_id] = query.asset_ids.as_slice() {
        member_driver(
            MemberColumn::Asset,
            asset_blob(*asset_id),
            MemberWalk::Postings,
            parameters,
        )
    } else if let Some(tag) = query.tags.first() {
        parameters.push(Value::Text(tag.clone()));
        clauses.push(format!("d.tag=?{}", parameters.len()));
        "main.event_metadata_tags d \
         JOIN journals j ON j.canonical_entity_id=d.event_id"
            .to_owned()
    } else {
        "journals j".to_owned()
    }
}
