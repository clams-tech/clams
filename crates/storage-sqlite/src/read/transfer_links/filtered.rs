#![doc = "Filtered transfer-link paging and inactive link counts."]

use clams_journal::decisions::TransferLinkStatus;

use crate::{
    SqliteReadView,
    api::{
        Page, PageLimit, StorageError,
        transfer_links::{ResolvedTransferLink, TransferLinkCursor, TransferLinkFilter},
    },
};

impl SqliteReadView {
    #[doc = "One keyset page of retained correspondences matching `filter` in link-identity order."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns invalid retained link facts or storage failures."]
    pub fn transfer_links_page_filtered(
        &self,
        filter: TransferLinkFilter,
        after: Option<TransferLinkCursor>,
        limit: PageLimit,
    ) -> Result<Page<ResolvedTransferLink, TransferLinkCursor>, StorageError> {
        match filter {
            TransferLinkFilter::All => self.transfer_links_page(after, limit),
            TransferLinkFilter::InactiveOnly => {
                let rows = super::super::checked_page_rows(limit.rows())?;
                let mut items: Vec<ResolvedTransferLink> = self
                    .transfer_links()?
                    .iter()
                    .filter(|item| {
                        matches!(item.status, TransferLinkStatus::Inactive(_))
                            && after.is_none_or(|cursor| item.link.id > cursor.after_id)
                    })
                    .take(rows.saturating_add(1))
                    .cloned()
                    .collect();
                let more = items.len() > rows;
                items.truncate(rows);
                let next = more
                    .then(|| {
                        items.last().map(|item| TransferLinkCursor {
                            after_id: item.link.id,
                        })
                    })
                    .flatten();
                Ok(Page { items, next })
            }
        }
    }

    #[doc = "Counts retained transfer correspondences whose resolved status is currently inactive."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns invalid retained link facts or storage failures."]
    pub fn inactive_transfer_link_count(&self) -> Result<u64, StorageError> {
        let count = self
            .transfer_links()?
            .iter()
            .filter(|item| matches!(item.status, TransferLinkStatus::Inactive(_)))
            .count();
        crate::api::checked_size_u64(count, "inactive transfer links")
    }
}
