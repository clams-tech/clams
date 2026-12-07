#![doc = r" SQL construction for filtered journal counts."]

use crate::api::StorageError;
use crate::api::event_metadata::EventMetadataField;
use crate::api::journal::JournalExcludedFilter;
use crate::codec::next_placeholder;
use crate::journal_members::{MemberColumn, MemberWalk, member_driver, of_connection};
use crate::journal_read::{add_amount_clause, add_kind_clauses};

use super::{
    JournalPageQuery, Value, account_blob, asset_blob, connection_blob, normalize_event_note_search,
};

pub(super) fn matched_query(
    connection: &rusqlite::Connection,
    query: &JournalPageQuery,
) -> Result<(String, String, Vec<Value>), StorageError> {
    let mut clauses = Vec::new();
    let mut parameters = Vec::new();
    let driver = count_driver(query, &mut parameters, &mut clauses);
    add_core_predicates(connection, query, &mut parameters, &mut clauses)?;
    add_metadata_predicates(query, &mut parameters, &mut clauses);
    if clauses.is_empty() {
        Ok((driver, "1".to_owned(), parameters))
    } else {
        Ok((driver, clauses.join(" AND "), parameters))
    }
}

fn add_core_predicates(
    connection: &rusqlite::Connection,
    query: &JournalPageQuery,
    parameters: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) -> Result<(), StorageError> {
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
    add_kind_clauses(
        query.kind.as_deref(),
        &query.exclude_kinds,
        parameters,
        clauses,
    );
    if let Some(event_id) = &query.event_id {
        parameters.push(Value::Text(event_id.clone()));
        clauses.push(format!("j.canonical_entity_id=?{}", parameters.len()));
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
        add_asset_predicate(&query.asset_ids, parameters, clauses);
    }
    add_amount_clause(
        connection,
        query.min_amount,
        query.max_amount,
        parameters,
        clauses,
    )?;
    Ok(())
}

fn add_metadata_predicates(
    query: &JournalPageQuery,
    parameters: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) {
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
    add_tags_any_predicate(&query.tags_any, parameters, clauses);
    for field in &query.has_fields {
        clauses.push(journal_field_predicate(*field).to_owned());
    }
    add_excluded_predicate(query.excluded, clauses);
    if let Some(note) = &query.note_contains {
        parameters.push(Value::Text(normalize_event_note_search(note)));
        clauses.push(format!(
            "EXISTS(SELECT 1 FROM main.event_metadata m \
             WHERE m.event_id=j.canonical_entity_id \
               AND instr(m.note_search,?{})>0)",
            parameters.len()
        ));
    }
    if let Some(search) = &query.search {
        add_search_predicate(search, parameters, clauses);
    }
}

fn add_search_predicate(search: &str, parameters: &mut Vec<Value>, clauses: &mut Vec<String>) {
    let lower = search.to_lowercase();
    let is_hex = lower.len() >= 4 && lower.bytes().all(|byte| byte.is_ascii_hexdigit());
    parameters.push(Value::Text(lower));
    let lower_param = parameters.len();
    parameters.push(Value::Text(normalize_event_note_search(search)));
    let normalized = parameters.len();
    let mut branches = vec![
        format!("instr(lower(j.canonical_entity_id),?{lower_param})=1"),
        format!("instr(lower(j.journal_id),?{lower_param})=1"),
        format!(
            "(lower(COALESCE(j.memo,'')) NOT LIKE 'lnbc%' \
              AND lower(COALESCE(j.memo,'')) NOT LIKE 'lntb%' \
              AND lower(COALESCE(j.memo,'')) NOT LIKE 'lnbcrt%' \
              AND lower(COALESCE(j.memo,'')) NOT LIKE 'lno1%' \
              AND instr(lower(COALESCE(j.memo,'')),?{lower_param})>0)"
        ),
        format!("instr(lower(COALESCE(j.label,'')),?{lower_param})>0"),
        format!("instr(lower(COALESCE(j.counterparty_address,'')),?{lower_param})=1"),
        format!(
            "EXISTS(SELECT 1 FROM main.event_metadata m WHERE m.event_id=j.canonical_entity_id AND instr(m.note_search,?{normalized})>0)"
        ),
        format!(
            "EXISTS(SELECT 1 FROM main.event_metadata_tags t WHERE t.event_id=j.canonical_entity_id AND instr(t.tag,?{lower_param})>0)"
        ),
    ];
    if is_hex {
        branches.push(format!(
            "instr(lower(COALESCE(j.payment_hash,'')),?{lower_param})>0"
        ));
        branches.push(format!(
            "instr(lower(j.canonical_entity_id),?{lower_param})>0"
        ));
        branches.push(format!("instr(lower(j.journal_id),?{lower_param})>0"));
    }
    clauses.push(format!("({})", branches.join(" OR ")));
}

fn add_tags_any_predicate(
    tags_any: &[String],
    parameters: &mut Vec<Value>,
    clauses: &mut Vec<String>,
) {
    if tags_any.is_empty() {
        return;
    }
    let mut positions = Vec::with_capacity(tags_any.len());
    for tag in tags_any {
        parameters.push(Value::Text(tag.clone()));
        positions.push(format!("?{}", parameters.len()));
    }
    clauses.push(format!(
        "EXISTS(SELECT 1 FROM main.event_metadata_tags t \
         WHERE t.event_id=j.canonical_entity_id AND t.tag IN ({}))",
        positions.join(",")
    ));
}

fn add_excluded_predicate(filter: JournalExcludedFilter, clauses: &mut Vec<String>) {
    match filter {
        JournalExcludedFilter::Include => {}
        JournalExcludedFilter::Exclude => clauses.push(
            "NOT EXISTS(SELECT 1 FROM main.event_metadata m \
             WHERE m.event_id=j.canonical_entity_id AND m.excluded=1)"
                .to_owned(),
        ),
        JournalExcludedFilter::Only => clauses.push(
            "EXISTS(SELECT 1 FROM main.event_metadata m \
             WHERE m.event_id=j.canonical_entity_id AND m.excluded=1)"
                .to_owned(),
        ),
    }
}

const fn journal_field_predicate(field: EventMetadataField) -> &'static str {
    match field {
        EventMetadataField::Note => {
            "EXISTS(SELECT 1 FROM main.event_metadata m WHERE m.event_id=j.canonical_entity_id AND m.note IS NOT NULL)"
        }
        EventMetadataField::Tag => {
            "EXISTS(SELECT 1 FROM main.event_metadata_tags t WHERE t.event_id=j.canonical_entity_id)"
        }
        EventMetadataField::Excluded => {
            "EXISTS(SELECT 1 FROM main.event_metadata m WHERE m.event_id=j.canonical_entity_id AND m.excluded=1)"
        }
        EventMetadataField::Rate => {
            "EXISTS(SELECT 1 FROM main.event_metadata m WHERE m.event_id=j.canonical_entity_id AND m.rate_pair IS NOT NULL)"
        }
        EventMetadataField::Treatment => {
            "EXISTS(SELECT 1 FROM main.event_metadata m WHERE m.event_id=j.canonical_entity_id AND m.tax_treatment IS NOT NULL)"
        }
        EventMetadataField::Custody => {
            "EXISTS(SELECT 1 FROM main.event_metadata m WHERE m.event_id=j.canonical_entity_id AND m.custody_asset_account IS NOT NULL)"
        }
        EventMetadataField::Account => {
            "EXISTS(SELECT 1 FROM main.journal_account_adjustments a WHERE a.event_id=j.canonical_entity_id)"
        }
    }
}

pub(super) const fn is_unfiltered(query: &JournalPageQuery) -> bool {
    is_unfiltered_core(query) && is_unfiltered_metadata(query)
}

const fn is_unfiltered_core(query: &JournalPageQuery) -> bool {
    query.time_from.is_none()
        && query.time_to.is_none()
        && query.kind.is_none()
        && query.exclude_kinds.is_empty()
        && query.account_id.is_none()
        && query.connection_id.is_none()
        && query.asset_ids.is_empty()
        && query.min_amount.is_none()
        && query.max_amount.is_none()
}

const fn is_unfiltered_metadata(query: &JournalPageQuery) -> bool {
    query.tags.is_empty()
        && query.tags_any.is_empty()
        && query.has_fields.is_empty()
        && matches!(query.excluded, JournalExcludedFilter::Include)
        && query.event_id.is_none()
        && query.note_contains.is_none()
        && query.search.is_none()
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
