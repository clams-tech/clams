#![doc = "Loads raw or effective counterleg candidates for txid transfer correlation from SQLite."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::{AccountKind, AssetAccount, ChartOfAccounts, StandardAccount};
use clams_journal::decisions::{JournalLine, TxidTransferCandidate};
use clams_ledger::{AccountId, ConnectionId, JournalId, PostingRole};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::sql;
use crate::api::StorageError;
use crate::codec::{decode_account, decode_connection, decode_datetime};
use crate::{UNIT_KIND_BITCOIN_TX, UNIT_KIND_STATEMENT_EVENT};

#[derive(Clone, Copy)]
pub(super) enum CandidateMode {
    RawUnlinked,
    EffectiveClearing(AccountId),
}

pub(super) fn clearing_account(connection: &Connection) -> Result<Option<AccountId>, StorageError> {
    let clearing = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    let exists = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM main.catalogue_accounts WHERE id=?1 AND deleted_at IS NULL)",
            params![clearing.to_string()],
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
    .map_err(StorageError::corrupt_because("invalid txid transfer chart"))?;
    let owned = chart.owned_asset_accounts();
    Ok((chart, owned))
}

pub(super) fn load_statement_candidates(
    connection: &Connection,
    chart: &ChartOfAccounts,
    owned: &BTreeSet<AccountId>,
    link_key: &[u8],
    mode: CandidateMode,
) -> Result<Vec<TxidTransferCandidate>, StorageError> {
    let query = candidate_query(false, matches!(mode, CandidateMode::EffectiveClearing(_)));
    let mut statement = connection.prepare_cached(&query).map_err(sql)?;
    let rows = statement
        .query(params![UNIT_KIND_STATEMENT_EVENT, link_key])
        .map_err(sql)?;
    collect_candidates(rows, chart, owned, mode)
}

pub(super) fn load_onchain_candidates(
    connection: &Connection,
    chart: &ChartOfAccounts,
    owned: &BTreeSet<AccountId>,
    network: &str,
    txid: &str,
    mode: CandidateMode,
) -> Result<Vec<TxidTransferCandidate>, StorageError> {
    let entity = format!("ce:v1:{network}:onchain-transaction:{txid}");
    let query = candidate_query(true, matches!(mode, CandidateMode::EffectiveClearing(_)));
    let mut statement = connection.prepare_cached(&query).map_err(sql)?;
    let rows = statement
        .query(params![UNIT_KIND_BITCOIN_TX, entity])
        .map_err(sql)?;
    collect_candidates(rows, chart, owned, mode)
}

fn candidate_query(onchain: bool, effective: bool) -> String {
    let custody_connection_filter = if onchain {
        " AND ci.connection_id=i.connection_id"
    } else {
        ""
    };
    let key_column = if onchain {
        "j.canonical_entity_id=?2"
    } else {
        "j.link_key=?2"
    };
    if effective {
        format!(
            "SELECT j.journal_id,j.timestamp_seconds,j.timestamp_nanos, \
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
             WHERE j.unit_kind=?1 AND {key_column} AND COALESCE(m.excluded,0)=0"
        )
    } else {
        format!(
            "SELECT j.journal_id,j.timestamp_seconds,j.timestamp_nanos, \
             l.line_id,p.account_id,i.connection_id,i.kind,i.provider_key,p.asset_id,p.side, \
             p.amount_mantissa,p.precision,p.role,p.account_id raw_account_id, \
             c.account_id custody_account,ci.connection_id custody_connection \
             FROM journals j \
             JOIN postings p ON p.journal_key=j.journal_key AND p.role=0 \
             JOIN posting_lines l ON l.line_key=p.line_key \
             JOIN instruments i ON i.instrument_key=p.instrument_key \
             LEFT JOIN postings c ON c.journal_key=j.journal_key AND c.asset_id=p.asset_id AND c.side<>p.side \
             LEFT JOIN instruments ci ON ci.instrument_key=c.instrument_key{custody_connection_filter} \
             WHERE j.unit_kind=?1 AND {key_column}"
        )
    }
}

struct PendingCandidate {
    at: clams_ledger::DateTime<clams_ledger::Utc>,
    side: clams_ledger::EntrySide,
    asset: clams_ledger::AssetId,
    amount: clams_ledger::Amount,
    custodies: BTreeSet<(ConnectionId, AccountId)>,
}

fn collect_candidates(
    mut rows: rusqlite::Rows<'_>,
    chart: &ChartOfAccounts,
    owned: &BTreeSet<AccountId>,
    mode: CandidateMode,
) -> Result<Vec<TxidTransferCandidate>, StorageError> {
    let mut by_line = BTreeMap::<JournalLine, PendingCandidate>::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let posting = crate::journal::decode_posting(row, 3)
            .map_err(|error| StorageError::Corruption(error.to_string()))?;
        if posting.role() != PostingRole::General {
            continue;
        }
        let raw_account = decode_account(&row.get::<_, Vec<u8>>(13).map_err(sql)?)?;
        if !eligible_account(chart, mode, raw_account, posting.account_id()) {
            continue;
        }
        let line = JournalLine {
            journal_id: JournalId::new(&row.get::<_, String>(0).map_err(sql)?).map_err(
                StorageError::corrupt_because("invalid txid transfer journal"),
            )?,
            line_id: posting.line_id().clone(),
        };
        let at = decode_datetime(
            row.get(1).map_err(sql)?,
            row.get(2).map_err(sql)?,
            "txid transfer journal",
        )?;
        let entry = by_line.entry(line).or_insert_with(|| PendingCandidate {
            at,
            side: posting.side(),
            asset: posting.asset_id(),
            amount: posting.amount(),
            custodies: BTreeSet::new(),
        });
        if let Some(custody) = row_custody(row, owned)? {
            entry.custodies.insert(custody);
        }
    }
    let mut candidates = Vec::new();
    for (line, pending) in by_line {
        let mut iter = pending.custodies.into_iter();
        let (Some(custody), None) = (iter.next(), iter.next()) else {
            continue;
        };
        candidates.push(TxidTransferCandidate {
            line,
            at: pending.at,
            side: pending.side,
            asset: pending.asset,
            amount: pending.amount,
            custody,
        });
    }
    Ok(candidates)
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
    let Some(account_bytes) = row.get::<_, Option<Vec<u8>>>(14).map_err(sql)? else {
        return Ok(None);
    };
    let Some(connection_bytes) = row.get::<_, Option<Vec<u8>>>(15).map_err(sql)? else {
        return Ok(None);
    };
    let account = decode_account(&account_bytes)?;
    if !owned.contains(&account) {
        return Ok(None);
    }
    let connection = decode_connection(&connection_bytes)?;
    Ok(Some((connection, account)))
}
