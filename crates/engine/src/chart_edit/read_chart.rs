#![doc = "Reads the current chart of accounts from a committed engine view for edits and reports."]

use clams_chart::ChartOfAccounts;
use clams_storage_sqlite::api::catalogue::MAX_CATALOGUE_ACCOUNTS;
use clams_storage_sqlite::api::{PageLimit, StorageError};

use crate::EngineRead;

pub(crate) fn read_chart(read: &EngineRead<'_>) -> Result<ChartOfAccounts, StorageError> {
    let mut accounts = Vec::new();
    let mut cursor = None;
    loop {
        let page = read.accounts(cursor.as_ref(), PageLimit::default())?;
        let actual_count = accounts.len().saturating_add(page.items.len());
        if actual_count > MAX_CATALOGUE_ACCOUNTS {
            let maximum = u64::try_from(MAX_CATALOGUE_ACCOUNTS).map_err(|error| {
                StorageError::InvalidInput(format!(
                    "chart limit does not fit the storage counter: {error}"
                ))
            })?;
            let actual = u64::try_from(actual_count).map_err(|error| {
                StorageError::InvalidInput(format!(
                    "chart count does not fit the storage counter: {error}"
                ))
            })?;
            return Err(StorageError::LimitExceeded {
                resource: "chart accounts",
                maximum,
                actual,
            });
        }
        for record in page.items {
            accounts.push(record.definition.to_chart_account()?);
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    ChartOfAccounts::try_new(accounts)
        .map_err(|error| StorageError::Corruption(format!("invalid chart: {error}")))
}
