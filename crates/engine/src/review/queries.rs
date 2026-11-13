#![doc = "Journal issue review queries over stored issues."]

use super::{EngineRead, Page, PageLimit, StorageError};

impl EngineRead<'_> {
    #[doc = r" Looks up one stored journal issue."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns stored-issue decoding or backend errors."]
    pub fn journal_issue(
        &self,
        id: &str,
    ) -> Result<Option<clams_storage_sqlite::api::JournalIssue>, StorageError> {
        self.view().journal_issue(id)
    }

    #[doc = r" Pages the stored journal issues in stable identity order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid cursor, page-limit, stored-issue decoding, or backend errors."]
    pub fn journal_issues(
        &self,
        cursor: Option<&clams_storage_sqlite::api::review::ReviewCursor<String>>,
        limit: PageLimit,
    ) -> Result<
        Page<
            clams_storage_sqlite::api::JournalIssue,
            clams_storage_sqlite::api::review::ReviewCursor<String>,
        >,
        StorageError,
    > {
        self.view().journal_issues(cursor, limit)
    }

    #[doc = r" Pages the stored journal issues a connection and kind filter keeps, filtering before paging."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid cursor, page-limit, stored-issue decoding, or backend errors."]
    pub fn journal_issues_filtered(
        &self,
        cursor: Option<&clams_storage_sqlite::api::review::ReviewCursor<String>>,
        limit: PageLimit,
        filter: clams_storage_sqlite::api::JournalIssueFilter,
    ) -> Result<
        Page<
            clams_storage_sqlite::api::JournalIssue,
            clams_storage_sqlite::api::review::ReviewCursor<String>,
        >,
        StorageError,
    > {
        self.view().journal_issues_filtered(cursor, limit, filter)
    }
}
