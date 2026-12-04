#![doc = "Loads raw or effective statement and settlement counterleg candidates for linked transfer correlation from SQLite."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::{AccountKind, AssetAccount, ChartOfAccounts, StandardAccount};
use clams_journal::decisions::{JournalLine, LinkedTransferCandidate};
use clams_ledger::{AccountId, ConnectionId, JournalId, PostingRole, Timestamp};
use rusqlite::{Connection, OptionalExtension as _, Row, params_from_iter, types::Value};

use super::sql;
use crate::api::StorageError;
use crate::codec::{
    account_blob, decode_account, decode_connection, decode_timestamp, placeholders,
};
use crate::{UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIGHTNING_HASH};

const CHUNK: usize = 250;

#[derive(Clone, Copy)]
pub(super) enum CandidateMode {
    RawUnlinked,
    EffectiveClearing(AccountId),
}

pub(super) fn clearing_account(connection: &Connection) -> Result<Option<AccountId>, StorageError> {
    let clearing = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    let exists = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM main.catalogue_accounts WHERE id=?1 AND deleted_revision IS NULL)",
            [account_blob(clearing).to_vec()],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(sql)?
        .unwrap_or(false);
    Ok(exists.then_some(clearing))
}

pub(super) fn load_chart(
    connection: &Connection,
) -> Result<(ChartOfAccounts, BTreeSet<AccountId>), StorageError> {
    let accounts = crate::catalogue::accounts::all_accounts(connection)?;
    let chart = ChartOfAccounts::try_new(
        accounts
            .values()
            .map(|record| record.definition.to_chart_account())
            .collect::<Result<Vec<_>, _>>()?,
    )
    .map_err(StorageError::corrupt_because(
        "invalid linked transfer chart",
    ))?;
    let owned = chart.owned_asset_accounts();
    Ok((chart, owned))
}

#[doc = "Batch-loads statement candidates for every link key in `link_keys`, grouped by `link_key`."]
pub(super) fn load_statement_candidates_batch(
    connection: &Connection,
    (chart, owned): (&ChartOfAccounts, &BTreeSet<AccountId>),
    link_keys: &[Vec<u8>],
    mode: CandidateMode,
) -> Result<BTreeMap<Vec<u8>, Vec<LinkedTransferCandidate>>, StorageError> {
    let mut grouped = BTreeMap::<Vec<u8>, Vec<LinkedTransferCandidate>>::new();
    let effective = matches!(mode, CandidateMode::EffectiveClearing(_));
    for chunk in link_keys.chunks(CHUNK) {
        let query = batch_candidate_query(
            "j.link_key",
            "",
            &format!("j.link_key IN ({})", placeholders(chunk.len())),
            effective,
        );
        let mut statement = connection.prepare(&query).map_err(sql)?;
        let params = chunk
            .iter()
            .map(|key| Value::Blob(key.clone()))
            .collect::<Vec<_>>();
        let rows = statement.query(params_from_iter(params)).map_err(sql)?;
        collect_grouped(rows, (chart, owned), mode, &mut grouped)?;
    }
    Ok(grouped)
}

#[doc = "Batch-loads owned on-chain settlement counterlegs for `entities`, grouped by `canonical_entity_id`."]
pub(super) fn load_onchain_settlements_batch(
    connection: &Connection,
    (chart, owned): (&ChartOfAccounts, &BTreeSet<AccountId>),
    entities: &[String],
    mode: CandidateMode,
) -> Result<BTreeMap<String, Vec<LinkedTransferCandidate>>, StorageError> {
    load_settlements_batch(
        connection,
        (chart, owned),
        ("j.canonical_entity_id", UNIT_KIND_BITCOIN_TX),
        entities,
        |entity| Value::Text(entity.clone()),
        mode,
    )
}

#[doc = "Batch-loads owned Lightning payment-hash counterlegs for `units`, grouped by `unit_key`."]
pub(super) fn load_lightning_settlements_batch(
    connection: &Connection,
    (chart, owned): (&ChartOfAccounts, &BTreeSet<AccountId>),
    units: &[Vec<u8>],
    mode: CandidateMode,
) -> Result<BTreeMap<Vec<u8>, Vec<LinkedTransferCandidate>>, StorageError> {
    load_settlements_batch(
        connection,
        (chart, owned),
        ("j.unit_key", UNIT_KIND_LIGHTNING_HASH),
        units,
        |unit| Value::Blob(unit.clone()),
        mode,
    )
}

fn load_settlements_batch<K: Ord + rusqlite::types::FromSql, I>(
    connection: &Connection,
    (chart, owned): (&ChartOfAccounts, &BTreeSet<AccountId>),
    (group_col, unit_kind): (&str, i64),
    items: &[I],
    to_value: impl Fn(&I) -> Value,
    mode: CandidateMode,
) -> Result<BTreeMap<K, Vec<LinkedTransferCandidate>>, StorageError> {
    let mut grouped = BTreeMap::<K, Vec<LinkedTransferCandidate>>::new();
    let effective = matches!(mode, CandidateMode::EffectiveClearing(_));
    for chunk in items.chunks(CHUNK) {
        let filter = format!(
            "j.unit_kind=?1 AND {group_col} IN ({})",
            placeholders_offset(2, chunk.len())
        );
        let query = batch_candidate_query(
            group_col,
            " AND ci.connection_id=i.connection_id",
            &filter,
            effective,
        );
        let mut statement = connection.prepare(&query).map_err(sql)?;
        let mut params = Vec::with_capacity(chunk.len().saturating_add(1));
        params.push(Value::Integer(unit_kind));
        params.extend(chunk.iter().map(&to_value));
        let rows = statement.query(params_from_iter(params)).map_err(sql)?;
        collect_grouped(rows, (chart, owned), mode, &mut grouped)?;
    }
    Ok(grouped)
}

#[doc = "Builds the Lightning payment-hash unit key for `(network, asset, hash)`."]
pub(super) fn lightning_unit_key(
    network: &str,
    asset: clams_ledger::AssetId,
    hash: &str,
) -> Vec<u8> {
    let mut unit = crate::lightning_partition(network, asset).into_bytes();
    unit.extend_from_slice(format!("hash:{hash}").as_bytes());
    unit
}

fn placeholders_offset(start: usize, count: usize) -> String {
    (start..start.saturating_add(count))
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn batch_candidate_query(
    group_col: &str,
    custody_connection_filter: &str,
    filter: &str,
    effective: bool,
) -> String {
    if effective {
        format!(
            "SELECT {group_col},j.journal_id,j.timestamp_seconds,j.timestamp_nanos, \
             l.line_id,COALESCE(a.account_id,p.account_id),i.connection_id,i.kind,i.provider_key,p.asset_id,p.side, \
             p.amount_mantissa,p.precision,p.role,p.account_id raw_account_id, \
             COALESCE(ca.account_id,c.account_id) custody_account,ci.connection_id custody_connection \
             FROM journals j \
             LEFT JOIN main.event_metadata m ON m.event_id=j.canonical_entity_id \
             JOIN postings p ON p.journal_key=j.journal_key AND p.role=0 \
             JOIN posting_lines l ON l.line_key=p.line_key \
             JOIN instruments i ON i.instrument_key=p.instrument_key \
             LEFT JOIN main.journal_account_adjustments a ON a.event_id=j.canonical_entity_id \
                 AND a.journal_id=j.journal_id AND a.line_id=l.line_id \
             LEFT JOIN postings c ON c.journal_key=j.journal_key AND c.asset_id=p.asset_id AND c.side<>p.side \
             LEFT JOIN instruments ci ON ci.instrument_key=c.instrument_key{custody_connection_filter} \
             LEFT JOIN posting_lines cl ON cl.line_key=c.line_key \
             LEFT JOIN main.journal_account_adjustments ca ON ca.event_id=j.canonical_entity_id \
                 AND ca.journal_id=j.journal_id AND ca.line_id=cl.line_id \
             WHERE {filter} AND COALESCE(m.excluded,0)=0 AND m.custody_asset_account IS NULL"
        )
    } else {
        format!(
            "SELECT {group_col},j.journal_id,j.timestamp_seconds,j.timestamp_nanos, \
             l.line_id,p.account_id,i.connection_id,i.kind,i.provider_key,p.asset_id,p.side, \
             p.amount_mantissa,p.precision,p.role,p.account_id raw_account_id, \
             c.account_id custody_account,ci.connection_id custody_connection \
             FROM journals j \
             JOIN postings p ON p.journal_key=j.journal_key AND p.role=0 \
             JOIN posting_lines l ON l.line_key=p.line_key \
             JOIN instruments i ON i.instrument_key=p.instrument_key \
             LEFT JOIN postings c ON c.journal_key=j.journal_key AND c.asset_id=p.asset_id AND c.side<>p.side \
             LEFT JOIN instruments ci ON ci.instrument_key=c.instrument_key{custody_connection_filter} \
             WHERE {filter}"
        )
    }
}

#[doc = "Collects grouped settlement/statement candidates from a batched query."]
fn collect_grouped<K: Ord + rusqlite::types::FromSql>(
    mut rows: rusqlite::Rows<'_>,
    (chart, owned): (&ChartOfAccounts, &BTreeSet<AccountId>),
    mode: CandidateMode,
    grouped: &mut BTreeMap<K, Vec<LinkedTransferCandidate>>,
) -> Result<(), StorageError> {
    let mut by_line = BTreeMap::<(K, JournalLine), PendingCandidate>::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let group_key: K = row.get(0).map_err(sql)?;
        record_pending_row(row, group_key, (chart, owned), mode, &mut by_line)?;
    }
    finish_grouped(by_line, grouped);
    Ok(())
}

struct PendingCandidate {
    at: Timestamp,
    side: clams_ledger::EntrySide,
    asset: clams_ledger::AssetId,
    amount: clams_ledger::Amount,
    custodies: BTreeSet<(ConnectionId, AccountId)>,
}

fn record_pending_row<K: Ord>(
    row: &Row<'_>,
    group_key: K,
    (chart, owned): (&ChartOfAccounts, &BTreeSet<AccountId>),
    mode: CandidateMode,
    by_line: &mut BTreeMap<(K, JournalLine), PendingCandidate>,
) -> Result<(), StorageError> {
    let posting = crate::journal::decode_posting(row, 4)
        .map_err(|error| StorageError::Corruption(error.to_string()))?;
    if posting.role() != PostingRole::General {
        return Ok(());
    }
    let raw_account = decode_account(&row.get::<_, Vec<u8>>(14).map_err(sql)?)?;
    if !eligible_account(chart, mode, raw_account, posting.account_id()) {
        return Ok(());
    }
    let line = JournalLine {
        journal_id: JournalId::new(&row.get::<_, String>(1).map_err(sql)?).map_err(
            StorageError::corrupt_because("invalid linked transfer journal"),
        )?,
        line_id: posting.line_id().clone(),
    };
    let at = decode_timestamp(
        row.get(2).map_err(sql)?,
        row.get(3).map_err(sql)?,
        "linked transfer journal",
    )?;
    let entry = by_line
        .entry((group_key, line))
        .or_insert_with(|| PendingCandidate {
            at,
            side: posting.side(),
            asset: posting.asset_id(),
            amount: posting.amount(),
            custodies: BTreeSet::new(),
        });
    if let Some(custody) = row_custody(row, owned)? {
        entry.custodies.insert(custody);
    }
    Ok(())
}

fn finish_grouped<K: Ord>(
    by_line: BTreeMap<(K, JournalLine), PendingCandidate>,
    grouped: &mut BTreeMap<K, Vec<LinkedTransferCandidate>>,
) {
    for ((group_key, line), pending) in by_line {
        let mut iter = pending.custodies.into_iter();
        let (Some(custody), None) = (iter.next(), iter.next()) else {
            continue;
        };
        grouped
            .entry(group_key)
            .or_default()
            .push(LinkedTransferCandidate {
                line,
                at: pending.at,
                side: pending.side,
                asset: pending.asset,
                amount: pending.amount,
                custody,
            });
    }
}

fn eligible_account(
    chart: &ChartOfAccounts,
    mode: CandidateMode,
    raw_account: AccountId,
    effective_account: AccountId,
) -> bool {
    match mode {
        CandidateMode::RawUnlinked => chart
            .get(effective_account)
            .is_some_and(|account| account.kind() != AccountKind::Asset),
        CandidateMode::EffectiveClearing(clearing) => {
            raw_account == clearing && effective_account == clearing
        }
    }
}

fn row_custody(
    row: &Row<'_>,
    owned: &BTreeSet<AccountId>,
) -> Result<Option<(ConnectionId, AccountId)>, StorageError> {
    let Some(account_bytes) = row.get::<_, Option<Vec<u8>>>(15).map_err(sql)? else {
        return Ok(None);
    };
    let Some(connection_bytes) = row.get::<_, Option<Vec<u8>>>(16).map_err(sql)? else {
        return Ok(None);
    };
    let account = decode_account(&account_bytes)?;
    if !owned.contains(&account) {
        return Ok(None);
    }
    let connection = decode_connection(&connection_bytes)?;
    Ok(Some((connection, account)))
}
