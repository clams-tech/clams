#![doc = r" Journal counts and posting pages."]

use super::*;

impl SqliteJournalRead<'_> {
    #[doc = r" Computes exact overall, kind, and distinct-connection counts with bounded output."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for an invalid or cursor-bearing query, count overflow, result"]
    #[doc = r" bounds, corrupt counts, or SQLite read failures."]
    pub fn counts(&self, query: &JournalPageQuery) -> Result<JournalCountSummary, StorageError> {
        crate::journal_counts::counts(self.view, self.limits, query)
    }

    #[doc = r" Streams every effective posting from selected whole journals without splitting a journal."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for invalid query bounds or cursors, an oversized journal, corrupt"]
    #[doc = r" posting data, or storage read failures."]
    pub fn posting_page(
        &self,
        query: &JournalPageQuery,
    ) -> Result<JournalPostingPage, StorageError> {
        let selected = self.select_page(query)?;
        let ids = selected
            .items
            .iter()
            .map(|item| JournalId::new(&item.candidate.id))
            .collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::corrupt_because("invalid journal identity"))?;
        let mut linked = self.linked_accounts(&ids)?;
        let mut custody = self.custody_accounts(&ids)?;
        let mut items = Vec::new();
        for (item, id) in selected.items.into_iter().zip(ids) {
            super::posting_projection::append(
                &self.view.connection,
                &item,
                &linked.remove(&id).unwrap_or_default(),
                &custody.remove(&id).unwrap_or_default(),
                &mut items,
            )?;
        }
        Ok(JournalPostingPage {
            items,
            next: selected.next,
        })
    }
}
