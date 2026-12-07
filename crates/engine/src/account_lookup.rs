#![doc = "Resolves account UUIDs and exact labels within one committed catalogue view."]

use clams_chart::{DisplayLabel, DisplayLabelError};
use clams_ledger::AccountId;
use clams_storage_sqlite::api::catalogue::AccountRecord;
use clams_storage_sqlite::api::{PageLimit, StorageError};
use thiserror::Error;

use crate::EngineRead;

#[doc = "Why a UUID or exact account-label selector could not identify one live account."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum AccountLookupError {
    #[doc = "The supplied selector is not a valid account display label or UUID."]
    #[error("invalid account selector: {0}")]
    InvalidSelector(#[source] DisplayLabelError),
    #[doc = "No live account has the supplied identity or exact label."]
    #[error("account {0} was not found")]
    NotFound(String),
    #[doc = "The selector identifies distinct accounts through UUID or label matching."]
    #[error(
        "account selector {selector} is ambiguous: it matches accounts {first} and {second}; choose another exact label or UUID"
    )]
    Ambiguous {
        #[doc = "Selector which matched more than one account."]
        selector: String,
        #[doc = "First matching identity in the captured view."]
        first: AccountId,
        #[doc = "Another distinct matching identity."]
        second: AccountId,
    },
    #[doc = "The committed account catalogue could not be read."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl EngineRead<'_> {
    #[doc = "Resolves a UUID, semantic key, or label (exact first, then case-insensitive) in this committed view."]
    #[doc = "Ambiguous matches across distinct accounts are rejected rather than choosing one silently."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid-selector, not-found, ambiguity, or underlying storage errors."]
    pub fn account_by_selector(&self, selector: &str) -> Result<AccountRecord, AccountLookupError> {
        DisplayLabel::new(selector).map_err(AccountLookupError::InvalidSelector)?;
        let mut exact = if let Ok(id) = selector.parse::<AccountId>() {
            self.account(id)?
        } else {
            None
        };
        let mut insensitive: Option<AccountRecord> = None;
        let mut all_accounts: Vec<(String, String)> = Vec::new();
        let lower = selector.to_lowercase();
        let mut cursor = None;
        loop {
            let page = self.accounts(cursor.as_ref(), PageLimit::default())?;
            for record in page.items {
                all_accounts.push((
                    record.definition.label.clone(),
                    record.definition.key.clone(),
                ));
                if record.definition.label == selector || record.definition.key == selector {
                    include_match(&mut exact, record, selector)?;
                } else if record.definition.label.to_lowercase() == lower
                    || record.definition.key.to_lowercase() == lower
                {
                    include_match(&mut insensitive, record, selector)?;
                }
            }
            match page.next {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        if let Some(found) = exact.or(insensitive) {
            return Ok(found);
        }
        Err(AccountLookupError::NotFound(not_found_detail(
            selector,
            &all_accounts,
        )))
    }

    #[doc = "Resolves a UUID or case-sensitive exact label among retired accounts in this committed view."]
    #[doc = "A label shared by two retired accounts, or matching another account's UUID, is rejected."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid-selector, not-found, ambiguity, or underlying storage errors."]
    pub fn retired_account_by_selector(
        &self,
        selector: &str,
    ) -> Result<AccountRecord, AccountLookupError> {
        DisplayLabel::new(selector).map_err(AccountLookupError::InvalidSelector)?;
        let mut matched = if let Ok(id) = selector.parse::<AccountId>() {
            self.view().retired_account(id)?
        } else {
            None
        };
        for record in self.view().retired_accounts_labelled(selector)? {
            include_match(&mut matched, record, selector)?;
        }
        matched.ok_or_else(|| AccountLookupError::NotFound(selector.to_owned()))
    }
}

fn include_match(
    matched: &mut Option<AccountRecord>,
    record: AccountRecord,
    selector: &str,
) -> Result<(), AccountLookupError> {
    if let Some(previous) = matched.as_ref()
        && previous.definition.id != record.definition.id
    {
        return Err(AccountLookupError::Ambiguous {
            selector: selector.to_owned(),
            first: previous.definition.id,
            second: record.definition.id,
        });
    }
    *matched = Some(record);
    Ok(())
}

fn not_found_detail(selector: &str, accounts: &[(String, String)]) -> String {
    let lower = selector.to_lowercase();
    let suggestions: Vec<String> = accounts
        .iter()
        .filter(|(label, key)| {
            label.to_lowercase().contains(&lower) || key.to_lowercase().contains(&lower)
        })
        .take(5)
        .map(|(label, key)| format!("`{label}` ({key})"))
        .collect();
    if suggestions.is_empty() {
        selector.to_owned()
    } else {
        format!("{selector} (similar: {})", suggestions.join(", "))
    }
}

