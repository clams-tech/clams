#![doc = r" Lookup of retired catalogue accounts."]

use crate::api::StorageError;
use crate::api::catalogue::AccountRecord;
use clams_ledger::AccountId;
use rusqlite::{Connection, params};

use super::rows::ACCOUNTS;

#[doc = r" Most retired accounts one label lookup returns: enough to tell a unique match from an ambiguous one."]
const LABEL_MATCHES: u32 = 2;

pub(super) fn retired_account(
    connection: &Connection,
    id: AccountId,
) -> Result<Option<AccountRecord>, StorageError> {
    ACCOUNTS.read_one(
        connection,
        "id=?1 AND deleted_at IS NOT NULL",
        params![id.to_string()],
    )
}

pub(super) fn retired_accounts_labelled(
    connection: &Connection,
    label: &str,
) -> Result<Vec<AccountRecord>, StorageError> {
    ACCOUNTS.read_all(
        connection,
        "label=?1 AND deleted_at IS NOT NULL ORDER BY id LIMIT ?2",
        params![label, LABEL_MATCHES],
    )
}
