#![doc = r" Account records stored as typed `catalogue_accounts` columns."]

use clams_ledger::Revision;
use rusqlite::{Row, Transaction, params};

use super::{RecordTable, column, parsed, parsed_optional, unknown_token};
use crate::api::StorageError;
use crate::api::catalogue::{
    AccountDefinition, AccountKind, AccountOrigin, AccountRecord, NormalBalance,
};
use crate::codec::map_sql_error;

#[doc = r" The account columns and their decoder."]
pub(crate) const ACCOUNTS: RecordTable<AccountRecord> = RecordTable {
    table: "catalogue_accounts",
    columns: "id,semantic_key,label,description,kind,normal_balance,origin,parent_id,sort_order,revision",
    decode,
    attach: None,
};

const fn kind_token(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Asset => "asset",
        AccountKind::Liability => "liability",
        AccountKind::Equity => "equity",
        AccountKind::Income => "income",
        AccountKind::Expense => "expense",
    }
}

fn kind(token: &str) -> Result<AccountKind, StorageError> {
    Ok(match token {
        "asset" => AccountKind::Asset,
        "liability" => AccountKind::Liability,
        "equity" => AccountKind::Equity,
        "income" => AccountKind::Income,
        "expense" => AccountKind::Expense,
        other => return Err(unknown_token("account kind", other)),
    })
}

const fn balance_token(balance: NormalBalance) -> &'static str {
    match balance {
        NormalBalance::Debit => "debit",
        NormalBalance::Credit => "credit",
    }
}

fn balance(token: &str) -> Result<NormalBalance, StorageError> {
    Ok(match token {
        "debit" => NormalBalance::Debit,
        "credit" => NormalBalance::Credit,
        other => return Err(unknown_token("account normal balance", other)),
    })
}

const fn origin_token(origin: AccountOrigin) -> &'static str {
    match origin {
        AccountOrigin::System => "system",
        AccountOrigin::Custom => "custom",
    }
}

fn origin(token: &str) -> Result<AccountOrigin, StorageError> {
    Ok(match token {
        "system" => AccountOrigin::System,
        "custom" => AccountOrigin::Custom,
        other => return Err(unknown_token("account origin", other)),
    })
}

fn decode(row: &Row<'_>) -> Result<AccountRecord, StorageError> {
    Ok(AccountRecord {
        definition: AccountDefinition {
            id: parsed(row, "id", "invalid account identity")?,
            key: column(row, "semantic_key")?,
            label: column(row, "label")?,
            description: column(row, "description")?,
            kind: kind(&column::<String>(row, "kind")?)?,
            normal_balance: balance(&column::<String>(row, "normal_balance")?)?,
            origin: origin(&column::<String>(row, "origin")?)?,
            parent_id: parsed_optional(row, "parent_id", "invalid parent account identity")?,
            order: column(row, "sort_order")?,
        },
        revision: Revision(column(row, "revision")?),
    })
}

#[doc = r" Inserts or replaces the live account row of `record`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid input for an invalid record and adapter errors from the write."]
pub(crate) fn write_account(
    tx: &Transaction<'_>,
    record: &AccountRecord,
) -> Result<(), StorageError> {
    record.validate()?;
    let definition = &record.definition;
    tx.execute(
        "INSERT INTO catalogue_accounts(id,semantic_key,label,description,kind,normal_balance,origin,parent_id,sort_order,revision) \
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(id) DO UPDATE SET \
         semantic_key=excluded.semantic_key,label=excluded.label,description=excluded.description,\
         kind=excluded.kind,normal_balance=excluded.normal_balance,origin=excluded.origin,\
         parent_id=excluded.parent_id,sort_order=excluded.sort_order,revision=excluded.revision,deleted_at=NULL",
        params![
            definition.id.to_string(),
            definition.key,
            definition.label,
            definition.description,
            kind_token(definition.kind),
            balance_token(definition.normal_balance),
            origin_token(definition.origin),
            definition.parent_id.map(|id| id.to_string()),
            definition.order,
            record.revision.0
        ],
    )
    .map_err(|e| map_sql_error("writing account", e))?;
    Ok(())
}
