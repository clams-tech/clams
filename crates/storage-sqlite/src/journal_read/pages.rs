#![doc = "Whole-journal browser pages bounded only by the requested result count."]

use super::*;

impl SqliteJournalRead<'_> {
    #[doc = "Reads up to the requested number of matching whole journals."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid query/cursor, decoding or storage failures."]
    pub fn page(&self, query: &JournalPageQuery) -> Result<JournalEventPage, StorageError> {
        let selected = self.select_page(query)?;
        let ids = selected
            .items
            .iter()
            .map(|item| {
                JournalId::new(&item.candidate.id)
                    .map_err(StorageError::corrupt_because("invalid selected journal ID"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let journals =
            self.candidate_groups(selected.items.iter().map(|item| &item.candidate), &ids)?;
        let mut linked = self.linked_accounts(&ids)?;
        let mut custody = self.custody_accounts(&ids)?;
        let mut items = Vec::with_capacity(journals.len());
        for (item, (journal, origin)) in selected.items.into_iter().zip(journals) {
            items.push(JournalEvent {
                linked_accounts: linked.remove(journal.id()).unwrap_or_default(),
                custody_accounts: custody.remove(journal.id()).unwrap_or_default(),
                journal,
                kind: item.candidate.kind,
                details: item.candidate.details,
                metadata: item.metadata,
                origin,
            });
        }
        Ok(JournalEventPage {
            items,
            next: selected.next,
        })
    }
}
