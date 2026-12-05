#![doc = "Bounded SQL reads of clearing legs and direct multi-connection owned-asset transfer postings."]

use std::collections::{BTreeSet, HashMap};

use clams_chart::{AssetAccount, StandardAccount};
use clams_journal::decisions::TransferLinkStatus;
use clams_ledger::{AccountId, Amount, AssetId, ConnectionId, Decimal, EntrySide};
use rusqlite::{params_from_iter, types::Value};

use super::SqliteJournalRead;
use crate::UNIT_KIND_LIGHTNING_HASH;
use crate::api::StorageError;
use crate::api::journal::{
    FlowTransferInputs, JournalWindow, StoredClearingGroup, StoredClearingLeg,
    StoredDirectTransferPosting,
};
use crate::codec::{
    account_blob, decode_account, decode_asset, decode_connection, decode_i128, map_sql_error,
};

const POSTING_JOINS: &str = "JOIN postings p ON p.journal_key = j.journal_key
    JOIN posting_lines l ON l.line_key = p.line_key
    JOIN instruments i ON i.instrument_key = p.instrument_key
    LEFT JOIN effective_adjustments a
      ON a.journal_id = j.journal_id AND a.event_id = j.canonical_entity_id
     AND a.line_id = l.line_id";

const NOT_EXCLUDED: &str = "NOT EXISTS (
    SELECT 1 FROM main.event_metadata m
    WHERE m.event_id = j.canonical_entity_id AND m.excluded = 1
)";

impl SqliteJournalRead<'_> {
    #[doc = "Loads non-excluded clearing legs and direct multi-connection owned-asset postings in `window`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns SQLite read or stored-row decoding errors."]
    pub fn flow_transfer_inputs(
        &self,
        window: &JournalWindow,
        owned_assets: &BTreeSet<AccountId>,
    ) -> Result<FlowTransferInputs, StorageError> {
        let clearing_id = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
        let links = self.view.transfer_links()?;
        let adjustments =
            crate::read::transfer_links::adjustments_cte(links, self.view.custody_overlays()?);
        let user_link_map = active_user_link_map(links);
        let clearing_legs =
            self.load_clearing_legs(window, &adjustments, clearing_id, &user_link_map)?;
        let direct_postings =
            self.load_direct_postings(window, &adjustments, clearing_id, owned_assets)?;
        Ok(FlowTransferInputs {
            clearing_legs,
            direct_postings,
        })
    }

    fn load_clearing_legs(
        &self,
        window: &JournalWindow,
        adjustments: &str,
        clearing_id: AccountId,
        user_links: &HashMap<(String, String), [u8; 16]>,
    ) -> Result<Vec<StoredClearingLeg>, StorageError> {
        let (time_clause, mut values) = super::movements::window_clause(window);
        values.push(Value::Blob(account_blob(clearing_id).to_vec()));
        let clearing_param = values.len();
        let sql = format!(
            "WITH RECURSIVE {adjustments}
             SELECT j.journal_key, j.journal_id, l.line_id, j.unit_kind, j.unit_key, j.link_key,
                    i.connection_id, p.asset_id, p.side, p.precision, p.amount_mantissa
             FROM journals j
             {POSTING_JOINS}
             WHERE {time_clause}
               AND COALESCE(a.account_id, p.account_id) = ?{clearing_param}
               AND {NOT_EXCLUDED}"
        );
        query_rows(
            &self.view.connection,
            &sql,
            &values,
            "loading clearing legs for flow report",
            |row| Ok(Some(decode_clearing_leg(row, user_links)?)),
        )
    }

    fn load_direct_postings(
        &self,
        window: &JournalWindow,
        adjustments: &str,
        clearing_id: AccountId,
        owned_assets: &BTreeSet<AccountId>,
    ) -> Result<Vec<StoredDirectTransferPosting>, StorageError> {
        let (time_clause, mut values) = super::movements::window_clause(window);
        values.push(Value::Blob(account_blob(clearing_id).to_vec()));
        let clearing_param = values.len();
        let sql = format!(
            "WITH RECURSIVE {adjustments},
             multi(journal_key) AS MATERIALIZED (
                 SELECT j.journal_key
                 FROM journals j
                 JOIN postings p ON p.journal_key = j.journal_key
                 JOIN instruments i ON i.instrument_key = p.instrument_key
                 WHERE {time_clause} AND {NOT_EXCLUDED}
                 GROUP BY j.journal_key
                 HAVING COUNT(DISTINCT i.connection_id) >= 2
             )
             SELECT j.journal_key, COALESCE(a.account_id, p.account_id),
                    i.connection_id, p.asset_id, p.side, p.precision, p.amount_mantissa
             FROM multi m
             JOIN journals j ON j.journal_key = m.journal_key
             {POSTING_JOINS}
             WHERE NOT EXISTS (
                 SELECT 1 FROM postings p2
                 JOIN posting_lines l2 ON l2.line_key = p2.line_key
                 LEFT JOIN effective_adjustments a2
                   ON a2.journal_id = j.journal_id AND a2.event_id = j.canonical_entity_id
                  AND a2.line_id = l2.line_id
                 WHERE p2.journal_key = j.journal_key
                   AND COALESCE(a2.account_id, p2.account_id) = ?{clearing_param}
             )"
        );
        let operation = "loading multi-connection transfer postings for flow report";
        query_rows(&self.view.connection, &sql, &values, operation, |row| {
            let account_bytes: Vec<u8> = row
                .get(1)
                .map_err(|error| map_sql_error(operation, error))?;
            if !owned_assets.contains(&decode_account(&account_bytes)?) {
                return Ok(None);
            }
            let journal_key: i64 = row
                .get(0)
                .map_err(|error| map_sql_error(operation, error))?;
            let fields = decode_posting_fields(row, 2, operation)?;
            Ok(Some(StoredDirectTransferPosting {
                journal_key,
                connection_id: fields.connection_id,
                asset_id: fields.asset_id,
                side: fields.side,
                amount: fields.amount,
            }))
        })
    }
}

fn query_rows<T>(
    connection: &rusqlite::Connection,
    sql: &str,
    values: &[Value],
    operation: &'static str,
    mut decode: impl FnMut(&rusqlite::Row<'_>) -> Result<Option<T>, StorageError>,
) -> Result<Vec<T>, StorageError> {
    let mut stmt = connection
        .prepare(sql)
        .map_err(|error| map_sql_error(operation, error))?;
    let mut rows = stmt
        .query(params_from_iter(values.iter()))
        .map_err(|error| map_sql_error(operation, error))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error(operation, error))?
    {
        if let Some(item) = decode(row)? {
            out.push(item);
        }
    }
    Ok(out)
}

fn active_user_link_map(
    links: &[crate::api::transfer_links::ResolvedTransferLink],
) -> HashMap<(String, String), [u8; 16]> {
    let mut map = HashMap::new();
    for resolved in links {
        if matches!(resolved.status, TransferLinkStatus::Active(_)) {
            let id = resolved.link.id.to_bytes();
            map.insert(
                (
                    resolved.link.from.journal_id.as_str().to_owned(),
                    resolved.link.from.line_id.as_str().to_owned(),
                ),
                id,
            );
            map.insert(
                (
                    resolved.link.to.journal_id.as_str().to_owned(),
                    resolved.link.to.line_id.as_str().to_owned(),
                ),
                id,
            );
        }
    }
    map
}

struct PostingFields {
    connection_id: ConnectionId,
    asset_id: AssetId,
    side: EntrySide,
    amount: Amount,
}

fn decode_posting_fields(
    row: &rusqlite::Row<'_>,
    start: usize,
    op: &'static str,
) -> Result<PostingFields, StorageError> {
    let conn_bytes: Vec<u8> = row.get(start).map_err(|error| map_sql_error(op, error))?;
    let asset_bytes: Vec<u8> = row
        .get(start.checked_add(1).unwrap_or(start))
        .map_err(|error| map_sql_error(op, error))?;
    let side_raw: i64 = row
        .get(start.checked_add(2).unwrap_or(start))
        .map_err(|error| map_sql_error(op, error))?;
    let precision_raw: i64 = row
        .get(start.checked_add(3).unwrap_or(start))
        .map_err(|error| map_sql_error(op, error))?;
    let mantissa_bytes: Vec<u8> = row
        .get(start.checked_add(4).unwrap_or(start))
        .map_err(|error| map_sql_error(op, error))?;
    Ok(PostingFields {
        connection_id: decode_connection(&conn_bytes)?,
        asset_id: decode_asset(&asset_bytes)?,
        side: if side_raw == 1 {
            EntrySide::Credit
        } else {
            EntrySide::Debit
        },
        amount: decode_amount(&mantissa_bytes, precision_raw)?,
    })
}

fn decode_clearing_leg(
    row: &rusqlite::Row<'_>,
    user_links: &HashMap<(String, String), [u8; 16]>,
) -> Result<StoredClearingLeg, StorageError> {
    let op = "decoding clearing leg";
    let journal_key: i64 = row.get(0).map_err(|error| map_sql_error(op, error))?;
    let journal_id: String = row.get(1).map_err(|error| map_sql_error(op, error))?;
    let line_id: String = row.get(2).map_err(|error| map_sql_error(op, error))?;
    let unit_kind: i64 = row.get(3).map_err(|error| map_sql_error(op, error))?;
    let unit_key: Vec<u8> = row.get(4).map_err(|error| map_sql_error(op, error))?;
    let link_key: Option<Vec<u8>> = row.get(5).map_err(|error| map_sql_error(op, error))?;
    let group = if let Some(&id) = user_links.get(&(journal_id, line_id)) {
        StoredClearingGroup::UserLink(id)
    } else if unit_kind == UNIT_KIND_LIGHTNING_HASH {
        StoredClearingGroup::Lightning(unit_key)
    } else if let Some(key) = link_key {
        StoredClearingGroup::Linked(key)
    } else {
        StoredClearingGroup::Linked(format!("unlinked:{journal_key}").into_bytes())
    };
    let fields = decode_posting_fields(row, 6, op)?;
    Ok(StoredClearingLeg {
        group,
        connection_id: fields.connection_id,
        asset_id: fields.asset_id,
        side: fields.side,
        amount: fields.amount,
    })
}

fn decode_amount(mantissa_bytes: &[u8], precision_raw: i64) -> Result<Amount, StorageError> {
    let precision = u8::try_from(precision_raw)
        .map_err(|error| StorageError::Corruption(format!("invalid precision: {error}")))?;
    let mantissa = decode_i128(mantissa_bytes, "posting amount")?;
    let value = Decimal::try_from_i128_with_scale(mantissa, u32::from(precision))
        .map_err(|error| StorageError::Corruption(format!("invalid posting decimal: {error}")))?;
    Amount::new(value, precision)
        .map_err(|error| StorageError::Corruption(format!("invalid posting amount: {error}")))
}
