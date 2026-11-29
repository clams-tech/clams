#![doc = r" Report-facing journal view with the per-line account override applied."]

use std::borrow::Cow;
use std::collections::BTreeMap;

use clams_ledger::{AccountId, JournalGroup, LineId, Posting};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::journal::JournalEvent;

#[doc = r" Applies the journal's account override and exclusion for any report consumer."]
#[doc = r""]
#[doc = r" The override is `EventMetadata::account_adjustments`: each entry replaces the"]
#[doc = r" account of one posting line and leaves every other fact unchanged. `None` means"]
#[doc = r" explicit report suppression only; it is not ownership, tax, or report-completeness"]
#[doc = r" evidence."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid metadata, a metadata identity mismatch, or an override naming a"]
#[doc = r" line the journal does not contain."]
pub fn effective_journal(event: &JournalEvent) -> Result<Option<JournalGroup>, StorageError> {
    Ok(effective_journal_cow(event)?.map(Cow::into_owned))
}

#[doc = r" Borrows the journal without cloning when no account override applies, or clones with overrides applied."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid metadata, a metadata identity mismatch, or an override naming a"]
#[doc = r" line the journal does not contain."]
pub(crate) fn effective_journal_cow(
    event: &JournalEvent,
) -> Result<Option<Cow<'_, JournalGroup>>, StorageError> {
    if event.metadata.excluded {
        event.metadata.validate()?;
        if event.metadata.event_id.as_str() != event.origin.canonical_entity_id() {
            return Err(StorageError::Corruption(
                "event metadata identity mismatch".to_owned(),
            ));
        }
        return Ok(None);
    }
    adjusted_journal_cow(event).map(Some)
}

#[doc = "Applies account decisions while retaining excluded journals for inspection."]
#[doc = "# Errors"]
#[doc = "Rejects invalid metadata, mismatched event identities and adjustments naming absent lines."]
pub fn adjusted_journal(event: &JournalEvent) -> Result<JournalGroup, StorageError> {
    adjusted_journal_cow(event).map(Cow::into_owned)
}

fn adjusted_journal_cow(event: &JournalEvent) -> Result<Cow<'_, JournalGroup>, StorageError> {
    event.metadata.validate()?;
    if event.metadata.event_id.as_str() != event.origin.canonical_entity_id() {
        return Err(StorageError::Corruption(
            "event metadata identity mismatch".to_owned(),
        ));
    }
    if event.linked_accounts.is_empty()
        && event.custody_accounts.is_empty()
        && event.metadata.account_adjustments.is_empty()
    {
        return Ok(Cow::Borrowed(&event.journal));
    }
    with_account_overrides(
        &event.journal,
        event
            .linked_accounts
            .iter()
            .map(|(line, account)| (line, *account))
            .chain(
                event
                    .custody_accounts
                    .iter()
                    .map(|(line, account)| (line, *account)),
            )
            .chain(
                event
                    .metadata
                    .adjustments_for(event.journal.id())
                    .map(|adjustment| (&adjustment.line_id, adjustment.account_id)),
            ),
    )
}

fn with_account_overrides<'a>(
    source: &'a JournalGroup,
    overrides: impl Iterator<Item = (&'a LineId, AccountId)>,
) -> Result<Cow<'a, JournalGroup>, StorageError> {
    let accounts: BTreeMap<&LineId, AccountId> = overrides
        .filter(|(line, _)| {
            source
                .postings()
                .binary_search_by(|posting| posting.line_id().cmp(line))
                .is_ok()
        })
        .collect();
    if accounts.is_empty() {
        return Ok(Cow::Borrowed(source));
    }
    let postings = source
        .postings()
        .iter()
        .map(|posting| {
            Posting::new(
                posting.line_id().clone(),
                accounts
                    .get(posting.line_id())
                    .copied()
                    .unwrap_or_else(|| posting.account_id()),
                posting.instrument(),
                posting.asset_id(),
                posting.side(),
                posting.amount(),
                posting.role(),
            )
        })
        .collect();
    JournalGroup::try_new(source.id().clone(), source.timestamp(), postings)
        .map(Cow::Owned)
        .map_err(|error| {
            StorageError::Corruption(format!("invalid journal with account override: {error}"))
        })
}
