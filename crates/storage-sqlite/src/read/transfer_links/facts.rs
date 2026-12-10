#![doc = "Shared chart loading, clearing lookup and row decoding for transfer endpoint facts."]

use std::collections::BTreeSet;

use clams_chart::{AccountKind, AssetAccount, ChartOfAccounts, StandardAccount};
use clams_journal::decisions::{TransferEndpointFacts, TransferEndpointKind};
use clams_ledger::AccountId;
use rusqlite::{Connection, Row, params};

use crate::api::StorageError;
use crate::api::catalogue::ConnectionConfigurationRecord;
use crate::codec::{account_blob, decode_account, decode_connection, decode_timestamp};

use super::error;

fn col(offset: usize, index: usize) -> Result<usize, StorageError> {
    offset
        .checked_add(index)
        .ok_or_else(|| StorageError::Corruption("transfer endpoint column offset overflow".into()))
}

pub(super) fn load_chart_and_owned(
    connection: &Connection,
) -> Result<(ChartOfAccounts, BTreeSet<AccountId>), StorageError> {
    let accounts = crate::catalogue::accounts::all_accounts(connection)?;
    let chart = ChartOfAccounts::try_new(
        accounts
            .values()
            .map(|record| record.definition.to_chart_account())
            .collect::<Result<Vec<_>, _>>()?,
    )
    .map_err(StorageError::corrupt_because("invalid transfer chart"))?;
    let owned = chart.owned_asset_accounts();
    Ok((chart, owned))
}

pub(super) fn clearing_account(connection: &Connection) -> Result<Option<AccountId>, StorageError> {
    let clearing = StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    let exists = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM main.catalogue_accounts WHERE id=?1 AND deleted_revision IS NULL)",
            params![account_blob(clearing).to_vec()],
            |row| row.get::<_, bool>(0),
        )
        .map_err(error)?;
    Ok(exists.then_some(clearing))
}

#[doc = "Decodes one endpoint-fact row starting at `offset` (`p.journal_key` at `offset + 0`)."]
pub(super) fn decode_endpoint_facts(
    row: &Row<'_>,
    offset: usize,
    chart: &ChartOfAccounts,
    owned: &BTreeSet<AccountId>,
) -> Result<Option<TransferEndpointFacts>, StorageError> {
    if row.get::<_, Option<i64>>(offset).map_err(error)?.is_none() {
        return Ok(None);
    }
    let posting = crate::journal::decode_posting(row, col(offset, 1)?)
        .map_err(|err| StorageError::Corruption(err.to_string()))?;
    let Some(account) = chart.get(posting.account_id()) else {
        return Ok(None);
    };
    let custodies = decode_row_custody(row, offset, owned)?;
    let unit: i64 = row.get(col(offset, 13)?).map_err(error)?;
    let network = decode_row_network(row, offset)?;
    let raw_clearing = decode_account(&row.get::<_, Vec<u8>>(col(offset, 22)?).map_err(error)?)?
        == StandardAccount::Asset(AssetAccount::InternalTransferClearing).id();
    let native_relation = is_native_relation(row, offset, unit, raw_clearing)?;
    Ok(Some(TransferEndpointFacts {
        account_id: posting.account_id(),
        counterparty: account.kind() != AccountKind::Asset,
        custodies,
        at: decode_timestamp(
            row.get(col(offset, 14)?).map_err(error)?,
            row.get(col(offset, 15)?).map_err(error)?,
            "transfer journal",
        )?,
        network,
        side: posting.side(),
        asset: posting.asset_id(),
        asset_code: row.get(col(offset, 24)?).map_err(error)?,
        amount: posting.amount(),
        ledger_role: posting.role(),
        excluded: row.get(col(offset, 11)?).map_err(error)?,
        account_override: row
            .get::<_, bool>(col(offset, 12)?)
            .map_err(error)?
            .then_some(posting.account_id()),
        native_relation,
        kind: endpoint_kind(unit),
    }))
}

fn decode_row_custody(
    row: &Row<'_>,
    offset: usize,
    owned: &BTreeSet<AccountId>,
) -> Result<Vec<(clams_ledger::ConnectionId, AccountId)>, StorageError> {
    let mut custodies = Vec::new();
    if let Some(bytes) = row
        .get::<_, Option<Vec<u8>>>(col(offset, 17)?)
        .map_err(error)?
    {
        let account = decode_account(&bytes)?;
        if owned.contains(&account) {
            let connection =
                decode_connection(&row.get::<_, Vec<u8>>(col(offset, 18)?).map_err(error)?)?;
            custodies.push((connection, account));
        }
    }
    Ok(custodies)
}

fn decode_row_network(row: &Row<'_>, offset: usize) -> Result<Option<String>, StorageError> {
    let configuration: Option<ConnectionConfigurationRecord> = row
        .get::<_, Option<Vec<u8>>>(col(offset, 20)?)
        .map_err(error)?
        .map(|bytes| crate::catalogue::decode(&bytes))
        .transpose()?;
    let reported = row
        .get::<_, Option<String>>(col(offset, 21)?)
        .map_err(error)?;
    let network = configuration.as_ref().and_then(|record| {
        crate::journal_read::connection_network(record.configuration.settings.as_ref(), reported)
    });
    Ok(network.or(row.get(col(offset, 16)?).map_err(error)?))
}

fn is_native_relation(
    row: &Row<'_>,
    offset: usize,
    unit: i64,
    raw_clearing: bool,
) -> Result<bool, StorageError> {
    let has_peers = matches!(
        unit,
        crate::UNIT_KIND_BITCOIN_TX
            | crate::UNIT_KIND_LIQUID_TRANSACTION
            | crate::UNIT_KIND_LIGHTNING_HASH
            | crate::UNIT_KIND_LIGHTNING_RECORD
    ) && row.get::<_, bool>(col(offset, 19)?).map_err(error)?;
    let native_clearing = matches!(
        unit,
        crate::UNIT_KIND_STATEMENT_EVENT
            | crate::UNIT_KIND_BITCOIN_TX
            | crate::UNIT_KIND_LIGHTNING_HASH
    ) && raw_clearing;
    let managed_linked = unit == crate::UNIT_KIND_MANAGED_BALANCE
        && raw_clearing
        && row.get::<_, bool>(col(offset, 23)?).map_err(error)?;
    Ok(has_peers || native_clearing || managed_linked)
}

const fn endpoint_kind(unit: i64) -> TransferEndpointKind {
    match unit {
        crate::UNIT_KIND_STATEMENT_EVENT | crate::UNIT_KIND_MANAGED_BALANCE => {
            TransferEndpointKind::Statement
        }
        crate::UNIT_KIND_BITCOIN_TX | crate::UNIT_KIND_LIQUID_TRANSACTION => {
            TransferEndpointKind::Onchain
        }
        _ => TransferEndpointKind::Other,
    }
}
