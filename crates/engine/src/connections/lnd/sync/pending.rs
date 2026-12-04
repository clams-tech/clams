#![doc = "Tracks how far a sync is in refreshing invoices the archive still holds open."]

use super::decode::Decoded;
use super::indexed::settled;
use super::{Flow, Stage};
use crate::Engine;
use crate::cause::because;
use crate::connections::SyncExecution;
use crate::connections::lightning_records::RECORDS_PER_CHECKPOINT;
use crate::connections::lnd::{LndConnectionError, LndSyncSession};
use clams_source::lnd_rest::{InvoicePageRequest, Request};
use clams_storage_sqlite::{LndCheckpoint, LndRecordKind};
use std::collections::{BTreeSet, VecDeque};

#[doc = "Where one sync is in refreshing the invoices the archive still holds open."]
pub(in crate::connections::lnd) struct PendingInvoices {
    open: VecDeque<u64>,
    open_set: BTreeSet<u64>,
    offset: u64,
    seen: BTreeSet<u64>,
    listed: bool,
}

impl PendingInvoices {
    fn start(open: Vec<u64>) -> Self {
        let open_set: BTreeSet<u64> = open.iter().copied().collect();
        let offset = open.first().map_or(0, |first| first.saturating_sub(1));
        Self {
            open: open.into(),
            open_set,
            offset,
            seen: BTreeSet::new(),
            listed: false,
        }
    }
}

impl LndSyncSession {
    #[doc = "Refreshes stored open invoices from LND's pending-only listing, then re-reads by add index"]
    #[doc = "the open invoices LND no longer lists, because those settled or were canceled."]
    pub(super) fn pending_invoices(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, LndConnectionError> {
        let connection_id = self.state.connection.id;
        let mut pending = match self.progress.pending.take() {
            Some(pending) => pending,
            None => {
                PendingInvoices::start(engine.store.read_lnd_open_invoice_indexes(connection_id)?)
            }
        };
        let mut checkpoint = LndCheckpoint::new(connection_id, self.state.settings.network);
        let converter = self.converter();
        let mut retry = false;
        while !pending.listed
            && !pending.open.is_empty()
            && checkpoint.invoices.len() < RECORDS_PER_CHECKPOINT
        {
            let Some(Decoded::Rows { rows, next }) = self.paged(execution, |limit| {
                Ok(Request::ListInvoices(
                    InvoicePageRequest::pending(pending.offset, limit)
                        .map_err(because(LndConnectionError::InvalidConfiguration))?,
                ))
            })?
            else {
                retry = true;
                break;
            };
            pending.listed = rows.len() < usize::from(self.progress.page_limit);
            pending.offset = next;
            for row in &rows {
                pending.seen.insert(row.key);
                let record = converter.invoice(row);
                if pending.open_set.contains(&row.key)
                    && engine
                        .store
                        .lnd_record(connection_id, LndRecordKind::Invoices, &record.provider_id)?
                        .is_some_and(|stored| stored.record == record.record)
                {
                    continue;
                }
                checkpoint.invoices.push(record);
            }
        }
        if pending.listed {
            pending.open.retain(|index| !pending.seen.contains(index));
            pending.seen.clear();
        }
        while pending.listed && !retry && checkpoint.invoices.len() < RECORDS_PER_CHECKPOINT {
            let Some(&index) = pending.open.front() else {
                break;
            };
            let request = Request::ListInvoices(
                InvoicePageRequest::new(index.saturating_sub(1), 1)
                    .map_err(because(LndConnectionError::InvalidConfiguration))?,
            );
            let Some(Decoded::Rows { rows, .. }) = self.strict_page(execution, &request)? else {
                retry = true;
                break;
            };
            checkpoint
                .invoices
                .extend(rows.iter().map(|row| converter.invoice(row)));
            pending.open.pop_front();
        }
        let wrote = !checkpoint.invoices.is_empty();
        if wrote {
            self.commit(engine, &mut checkpoint)?;
        }
        let ended = pending.open.is_empty();
        if ended {
            self.progress.stage = Stage::Payments;
        } else {
            self.progress.pending = Some(pending);
        }
        Ok(settled(retry, wrote, ended))
    }
}
