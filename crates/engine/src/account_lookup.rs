#![doc = "Resolves account UUIDs and exact labels within one committed catalogue view."]

use clams_chart::{DisplayLabel, DisplayLabelError};
use clams_ledger::AccountId;
use clams_storage_sqlite::api::catalogue::AccountRecord;
use clams_storage_sqlite::api::{PageLimit, StorageError};
use thiserror::Error;

use crate::EngineRead;

#[doc = "Why a UUID or exact account-label selector could not identify one live account."]
#[derive(Debug, Error)]
pub enum AccountLookupError {
    #[doc = "The supplied selector is not a valid account display label or UUID."]
    #[error("invalid account selector: {0}")]
    InvalidSelector(#[source] DisplayLabelError),
    #[doc = "No live account has the supplied identity or exact label."]
    #[error("account {0} was not found; run chart account list to find its UUID or exact label")]
    NotFound(String),
    #[doc = "The selector identifies distinct accounts through UUID or label matching."]
    #[error(
        "account selector {selector} is ambiguous: it matches accounts {first} and {second}; run chart account list and use another exact label or UUID"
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
    #[doc = "Resolves a UUID or case-sensitive exact label in this committed view."]
    #[doc = "Labels remain unique only among siblings. Multiple labels, or a label matching"]
    #[doc = "another account's UUID, are rejected rather than choosing one account silently."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid-selector, not-found, ambiguity, or underlying storage errors."]
    pub fn account_by_selector(&self, selector: &str) -> Result<AccountRecord, AccountLookupError> {
        DisplayLabel::new(selector).map_err(AccountLookupError::InvalidSelector)?;
        let mut matched = if let Ok(id) = selector.parse::<AccountId>() {
            self.account(id)?
        } else {
            None
        };
        let mut cursor = None;
        loop {
            let page = self.accounts(cursor.as_ref(), PageLimit::default())?;
            for record in page.items {
                if record.definition.label == selector {
                    include_match(&mut matched, record, selector)?;
                }
            }
            match page.next {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        matched.ok_or_else(|| AccountLookupError::NotFound(selector.to_owned()))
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

