#![doc = "Reads and edits user transfer correspondences through the storage owner's atomic transactions."]

mod suggest;

pub use suggest::{TransferSuggestRequest, TransferSuggestionView, TransferSuggestionsView};

use crate::{CancellationToken, Engine, EngineRead, JournalReadError, WriteMode};
use clams_journal::decisions::TransferLinkStatus;
use clams_storage_sqlite::api::{
    Page, PageLimit, StorageError, TransferLinkId,
    transfer_links::{
        ResolvedTransferLink, TransferLink, TransferLinkCursor, TransferLinkFilter,
        TransferLinkOutcome,
    },
};

impl EngineRead<'_> {
    #[doc = "Lists every active or inactive transfer decision against the current published journals."]
    #[doc = "# Errors"]
    #[doc = "Returns unavailable or stale journals and storage failures."]
    pub fn transfer_links(&self) -> Result<Vec<ResolvedTransferLink>, JournalReadError> {
        Engine::select_active_generation_from_read(self.view(), &CancellationToken::default())?;
        Ok(self.view().transfer_links()?.to_vec())
    }

    #[doc = "Lists one keyset page of active or inactive transfer decisions in link-identity order."]
    #[doc = "# Errors"]
    #[doc = "Returns unavailable or stale journals and storage failures."]
    pub fn transfer_links_page(
        &self,
        after: Option<TransferLinkCursor>,
        limit: PageLimit,
    ) -> Result<Page<ResolvedTransferLink, TransferLinkCursor>, JournalReadError> {
        Engine::select_active_generation_from_read(self.view(), &CancellationToken::default())?;
        Ok(self.view().transfer_links_page(after, limit)?)
    }

    #[doc = "Lists one keyset page of transfer decisions matching `filter` in link-identity order."]
    #[doc = "# Errors"]
    #[doc = "Returns unavailable or stale journals and storage failures."]
    pub fn transfer_links_page_filtered(
        &self,
        filter: TransferLinkFilter,
        after: Option<TransferLinkCursor>,
        limit: PageLimit,
    ) -> Result<Page<ResolvedTransferLink, TransferLinkCursor>, JournalReadError> {
        Engine::select_active_generation_from_read(self.view(), &CancellationToken::default())?;
        Ok(self
            .view()
            .transfer_links_page_filtered(filter, after, limit)?)
    }

    #[doc = "Counts retained transfer links that are currently inactive in the active generation."]
    #[doc = "# Errors"]
    #[doc = "Returns storage failures."]
    pub fn inactive_transfer_link_count(&self) -> Result<u64, StorageError> {
        self.view().inactive_transfer_link_count()
    }
}

impl Engine {
    #[doc = "Resolves and writes a transfer correspondence in one immediate transaction; dry runs roll it back."]
    #[doc = "# Errors"]
    #[doc = "Returns stale journals, rejected correspondences or storage failures without durable changes."]
    pub fn link_transfer(
        &mut self,
        request: &TransferLink,
        mode: WriteMode,
    ) -> Result<(TransferLinkOutcome, TransferLinkStatus), JournalReadError> {
        Self::select_active_generation_from_read(
            self.read()?.view(),
            &CancellationToken::default(),
        )?;
        self.store
            .insert_transfer_link(request, mode)
            .map_err(Into::into)
    }

    #[doc = "Removes a correspondence even when its sources are absent; dry runs roll back."]
    #[doc = "# Errors"]
    #[doc = "Returns revision overflow or storage failures without durable changes."]
    pub fn delete_transfer_link(
        &mut self,
        id: TransferLinkId,
        mode: WriteMode,
    ) -> Result<TransferLinkOutcome, StorageError> {
        self.store.delete_transfer_link(id, mode)
    }
}

pub(crate) fn relevant(
    link: &ResolvedTransferLink,
    query: &clams_storage_sqlite::api::journal::JournalReportQuery,
    network: Option<&str>,
) -> bool {
    link.endpoints.iter().flatten().any(|facts| {
        (query.asset_ids.is_empty() || query.asset_ids.contains(&facts.asset))
            && network.is_none_or(|network| {
                network
                    == facts
                        .network
                        .as_deref()
                        .unwrap_or(clams_reports::UNSCOPED_NETWORK)
            })
            && query.time_from.is_none_or(|from| facts.at >= from)
            && query.time_to.is_none_or(|to| facts.at < to)
    })
}

pub(crate) fn same_pool(
    link: &ResolvedTransferLink,
    terms: clams_journal::decisions::TransferTerms,
    network: &str,
) -> bool {
    terms.asset == terms.arrival_asset
        && link.endpoints.iter().flatten().all(|facts| {
            facts
                .network
                .as_deref()
                .unwrap_or(clams_reports::UNSCOPED_NETWORK)
                == network
        })
}
