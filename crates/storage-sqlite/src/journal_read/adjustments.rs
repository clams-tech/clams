#![doc = r" Journal page candidates selected by account adjustments."]

use super::candidate_decode::CANDIDATE_COLUMNS;
use super::*;

impl SqliteJournalRead<'_> {
    pub(super) fn account_adjustment_candidates(
        &self,
        query: &JournalPageQuery,
        maximum: u64,
    ) -> Result<Vec<Candidate>, StorageError> {
        let account = query.account_id.ok_or_else(|| {
            StorageError::InvalidInput("account adjustment query requires an account".to_owned())
        })?;
        let comparison = match query.order {
            JournalPageOrder::Ascending => ">",
            JournalPageOrder::Descending => "<",
        };
        let order = match query.order {
            JournalPageOrder::Ascending => "ASC",
            JournalPageOrder::Descending => "DESC",
        };
        let mut values = vec![Value::Blob(account_blob(account).to_vec())];
        let mut clauses = Vec::new();
        add_time_window_clauses(
            query.time_from,
            query.time_to,
            "j",
            &mut values,
            &mut clauses,
        );
        if let Some(kind) = &query.kind {
            values.push(Value::Text(kind.clone()));
            clauses.push(format!("j.kind=?{}", values.len()));
        }
        if let Some(event_id) = &query.event_id {
            values.push(Value::Text(event_id.clone()));
            clauses.push(format!("j.canonical_entity_id=?{}", values.len()));
        }
        add_asset_membership_clause(&query.asset_ids, &mut values, &mut clauses);
        add_amount_clause(
            &self.view.connection,
            query.min_amount,
            query.max_amount,
            &mut values,
            &mut clauses,
        )?;
        if let Some(cursor) = &query.after {
            values.push(Value::Integer(cursor.timestamp_seconds));
            let seconds = values.len();
            values.push(Value::Integer(i64::from(cursor.timestamp_nanos)));
            let nanos = values.len();
            values.push(Value::Text(cursor.kind.clone()));
            let kind = values.len();
            values.push(Value::Text(cursor.journal_id.clone()));
            let id = values.len();
            clauses.push(format!(
                "(j.timestamp_seconds,j.timestamp_nanos,j.kind,j.journal_id) {comparison} (?{seconds},?{nanos},?{kind},?{id})"
            ));
        }
        values.push(Value::Integer(i64::try_from(maximum).unwrap_or(i64::MAX)));
        let limit = values.len();
        let suffix = if clauses.is_empty() {
            String::new()
        } else {
            format!(" AND {}", clauses.join(" AND "))
        };
        let sql = format!(
            "SELECT DISTINCT {CANDIDATE_COLUMNS}
             FROM effective_adjustments x
             CROSS JOIN journals j ON j.journal_id=x.journal_id AND j.canonical_entity_id=x.event_id
             CROSS JOIN posting_lines l ON l.line_id=x.line_id
             CROSS JOIN postings p ON p.journal_key=j.journal_key AND p.line_key=l.line_key
             WHERE x.account_id=?1{suffix}
             ORDER BY j.timestamp_seconds {order},j.timestamp_nanos {order},j.kind {order},j.journal_id {order}
             LIMIT ?{limit}"
        );
        read_candidates(
            self.view,
            &sql,
            &values,
            "journal account adjustment candidates",
        )
    }

    pub(super) fn report_account_adjustment_candidates(
        &self,
        query: &JournalReportQuery,
        maximum: u64,
    ) -> Result<Vec<Candidate>, StorageError> {
        let account = query.account_id.ok_or_else(|| {
            StorageError::InvalidInput("report adjustment query requires an account".to_owned())
        })?;
        let mut values = vec![Value::Blob(account_blob(account).to_vec())];
        let mut clauses = Vec::new();
        add_time_window_clauses(
            query.time_from,
            query.time_to,
            "j",
            &mut values,
            &mut clauses,
        );
        add_asset_membership_clause(&query.asset_ids, &mut values, &mut clauses);
        if let Some(cursor) = &query.after {
            values.push(Value::Integer(cursor.timestamp_seconds));
            let seconds = values.len();
            values.push(Value::Integer(i64::from(cursor.timestamp_nanos)));
            let nanos = values.len();
            values.push(Value::Text(cursor.journal_id.clone()));
            let id = values.len();
            clauses.push(format!(
                "(j.timestamp_seconds,j.timestamp_nanos,j.journal_id)>(?{seconds},?{nanos},?{id})"
            ));
        }
        values.push(Value::Integer(i64::try_from(maximum).unwrap_or(i64::MAX)));
        let limit = values.len();
        let suffix = if clauses.is_empty() {
            String::new()
        } else {
            format!(" AND {}", clauses.join(" AND "))
        };
        let sql = format!(
            "SELECT DISTINCT {CANDIDATE_COLUMNS}
             FROM effective_adjustments x
             CROSS JOIN journals j ON j.journal_id=x.journal_id AND j.canonical_entity_id=x.event_id
             CROSS JOIN posting_lines l ON l.line_id=x.line_id
             CROSS JOIN postings p ON p.journal_key=j.journal_key AND p.line_key=l.line_key
             WHERE x.account_id=?1{suffix}
             ORDER BY j.timestamp_seconds,j.timestamp_nanos,j.journal_id
             LIMIT ?{limit}"
        );
        read_candidates(
            self.view,
            &sql,
            &values,
            "journal report adjustment candidates",
        )
    }
}
