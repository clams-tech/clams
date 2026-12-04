#![doc = "Projects the read snapshot's resolved link accounts onto selected journal identities."]

use super::SqliteJournalRead;
use clams_journal::decisions::TransferLinkStatus;
use clams_ledger::{AccountId, JournalId, LineId};
use std::collections::{BTreeMap, BTreeSet};

impl SqliteJournalRead<'_> {
    pub(super) fn linked_accounts(
        &self,
        ids: &[JournalId],
    ) -> Result<BTreeMap<JournalId, Vec<(LineId, AccountId)>>, crate::api::StorageError> {
        let mut accounts = BTreeMap::<JournalId, Vec<(LineId, AccountId)>>::new();
        if self.raw_source {
            return Ok(accounts);
        }
        let links = self.view.transfer_links()?;
        if links.is_empty() {
            return Ok(accounts);
        }
        let ids = ids.iter().collect::<BTreeSet<_>>();
        for resolved in links {
            let TransferLinkStatus::Active(terms) = resolved.status else {
                continue;
            };
            for endpoint in [&resolved.link.from, &resolved.link.to] {
                if ids.contains(&endpoint.journal_id) {
                    accounts
                        .entry(endpoint.journal_id.clone())
                        .or_default()
                        .push((endpoint.line_id.clone(), terms.clearing_account));
                }
            }
        }
        Ok(accounts)
    }

    pub(super) fn custody_accounts(
        &self,
        ids: &[JournalId],
    ) -> Result<BTreeMap<JournalId, Vec<(LineId, AccountId)>>, crate::api::StorageError> {
        let mut accounts = BTreeMap::<JournalId, Vec<(LineId, AccountId)>>::new();
        if self.raw_source {
            return Ok(accounts);
        }
        let overlays = self.view.custody_overlays()?;
        if overlays.is_empty() {
            return Ok(accounts);
        }
        let ids = ids.iter().collect::<BTreeSet<_>>();
        for overlay in overlays {
            if ids.contains(&overlay.journal) {
                accounts
                    .entry(overlay.journal.clone())
                    .or_default()
                    .push((overlay.line.clone(), overlay.account));
            }
        }
        Ok(accounts)
    }
}
