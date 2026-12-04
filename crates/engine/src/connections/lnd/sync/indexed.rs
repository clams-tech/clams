#![doc = "LND index-based paging with the provider's add and offset indexes."]

use super::decode::{DecodeFailure, Decoded, decode, request_name};
use super::fetch::Fetched;
use super::{Flow, Stage};
use crate::Engine;
use crate::cause::because;
use crate::connections::SyncExecution;
use crate::connections::lightning_records::RECORDS_PER_CHECKPOINT;
use crate::connections::lnd::{
    LndConnectionError, LndSyncCompletion, LndSyncProgress, LndSyncSession,
};
use clams_source::lnd_rest::{
    ForwardPageCursor, ForwardPageRequest, InvoicePageRequest, PaymentPageRequest, Request,
};
use clams_storage_sqlite::{
    LndCheckpoint, LndForwardCursor, LndInvoiceCursor, LndPaymentCursor, LndRecordKind,
};
use std::collections::VecDeque;

pub(super) enum Page {
    Rows(Decoded),
    Retry,
    TooLarge,
}

impl LndSyncSession {
    pub(super) fn page(
        &mut self,
        execution: &mut SyncExecution<'_>,
        request: &Request,
    ) -> Result<Page, LndConnectionError> {
        let max_bytes = super::super::MAX_RESPONSE_BYTES;
        let name = request_name(request);
        let body = match self.fetch(execution, request)? {
            Fetched::Body(body) => body,
            Fetched::Failed => return Ok(Page::Retry),
            Fetched::TooLarge => return Ok(Page::TooLarge),
        };
        match decode(self.state.settings.transport, request, &body, max_bytes) {
            Ok(decoded) => Ok(Page::Rows(decoded)),
            Err(DecodeFailure::TooLarge) => Ok(Page::TooLarge),
            Err(failure) => Err(because(LndConnectionError::UnreadableResponse {
                request: name,
            })(failure)),
        }
    }

    fn shrink_page_limit(&mut self, request: &Request) -> Result<(), LndConnectionError> {
        let smaller = self.progress.page_limit / 2;
        if smaller == 0 {
            return Err(LndConnectionError::ResponseTooLarge {
                request: request_name(request),
            });
        }
        self.progress.page_limit = smaller;
        Ok(())
    }

    pub(super) fn paged(
        &mut self,
        execution: &mut SyncExecution<'_>,
        build: impl Fn(u16) -> Result<Request, LndConnectionError>,
    ) -> Result<Option<Decoded>, LndConnectionError> {
        loop {
            let request = build(self.progress.page_limit)?;
            match self.page(execution, &request)? {
                Page::Rows(decoded) => return Ok(Some(decoded)),
                Page::Retry => return Ok(None),
                Page::TooLarge => self.shrink_page_limit(&request)?,
            }
        }
    }

    pub(super) fn strict_page(
        &mut self,
        execution: &mut SyncExecution<'_>,
        request: &Request,
    ) -> Result<Option<Decoded>, LndConnectionError> {
        match self.page(execution, request)? {
            Page::Rows(decoded) => Ok(Some(decoded)),
            Page::Retry => Ok(None),
            Page::TooLarge => Err(LndConnectionError::ResponseTooLarge {
                request: request_name(request),
            }),
        }
    }

    fn refresh_in_flight_payments(
        &mut self,
        engine: &Engine,
        execution: &mut SyncExecution<'_>,
        checkpoint: &mut LndCheckpoint,
        records: &mut usize,
    ) -> Result<bool, LndConnectionError> {
        let connection_id = self.state.connection.id;
        let converter = self.converter();
        let mut queue = match self.progress.in_flight_payments.take() {
            Some(queue) => queue,
            None if self.progress.full.is_some() => VecDeque::new(),
            None => engine
                .store
                .read_lnd_in_flight_payment_indexes(connection_id)?
                .into(),
        };
        let mut retry = false;
        while *records < RECORDS_PER_CHECKPOINT {
            let Some(index) = queue.pop_front() else {
                break;
            };
            let request = Request::ListPayments(
                PaymentPageRequest::new(index.saturating_sub(1), 1)
                    .map_err(because(LndConnectionError::InvalidConfiguration))?,
            );
            let Some(Decoded::Rows { rows, .. }) = self.strict_page(execution, &request)? else {
                queue.push_front(index);
                retry = true;
                break;
            };
            *records = records.saturating_add(rows.len());
            for row in &rows {
                let record = converter.payment(row);
                if engine
                    .store
                    .lnd_record(connection_id, LndRecordKind::Payments, &record.provider_id)?
                    .is_some_and(|stored| stored.record == record.record)
                {
                    continue;
                }
                checkpoint.payments.push(record);
            }
        }
        self.progress.in_flight_payments = Some(queue);
        Ok(retry)
    }

    fn collect_indexed_pages(
        &mut self,
        execution: &mut SyncExecution<'_>,
        invoices: bool,
        (mut offset, mut high): (u64, u64),
        checkpoint: &mut LndCheckpoint,
        records: &mut usize,
    ) -> Result<(u64, u64, bool, bool), LndConnectionError> {
        let converter = self.converter();
        let mut ended = false;
        let mut retry = false;
        while *records < RECORDS_PER_CHECKPOINT {
            let Some(Decoded::Rows { rows, next }) = self.paged(execution, |limit| {
                Ok(if invoices {
                    Request::ListInvoices(
                        InvoicePageRequest::new(offset, limit)
                            .map_err(because(LndConnectionError::InvalidConfiguration))?,
                    )
                } else {
                    Request::ListPayments(
                        PaymentPageRequest::new(offset, limit)
                            .map_err(because(LndConnectionError::InvalidConfiguration))?,
                    )
                })
            })?
            else {
                retry = true;
                break;
            };
            if rows.is_empty() {
                ended = true;
                break;
            }
            *records = records.saturating_add(rows.len());
            if invoices {
                checkpoint
                    .invoices
                    .extend(crate::connections::archived_record::par_map_in_order(
                        rows,
                        |row| converter.invoice(&row),
                    ));
            } else {
                checkpoint
                    .payments
                    .extend(crate::connections::archived_record::par_map_in_order(
                        rows,
                        |row| converter.payment(&row),
                    ));
            }
            offset = next;
            high = high.max(next);
        }
        Ok((offset, high, ended, retry))
    }

    pub(super) fn indexed(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, LndConnectionError> {
        let connection_id = self.state.connection.id;
        let resume = self.resume(engine)?;
        let invoices = self.progress.stage == Stage::Invoices;
        let mut checkpoint = LndCheckpoint::new(connection_id, self.state.settings.network);
        let mut records = 0_usize;
        let mut retry = if invoices {
            false
        } else {
            self.refresh_in_flight_payments(engine, execution, &mut checkpoint, &mut records)?
        };
        let in_flight_done = invoices
            || self
                .progress
                .in_flight_payments
                .as_ref()
                .is_none_or(VecDeque::is_empty);
        let (start_offset, start_high) = if invoices {
            let stored = resume.invoices.add_index;
            (stored, stored)
        } else {
            let stored = resume.payments.index_offset;
            (self.progress.payment_offset.unwrap_or(stored), stored)
        };
        let (offset, high, ended) = if in_flight_done && !retry {
            let (next_offset, next_high, next_ended, next_retry) = self.collect_indexed_pages(
                execution,
                invoices,
                (start_offset, start_high),
                &mut checkpoint,
                &mut records,
            )?;
            retry = next_retry;
            (next_offset, next_high, next_ended)
        } else {
            (start_offset, start_high, false)
        };
        if invoices {
            checkpoint.push_cursor(LndInvoiceCursor { add_index: high }.entry());
        } else {
            self.progress.payment_offset = Some(offset);
            checkpoint.push_cursor(LndPaymentCursor { index_offset: high }.entry());
        }
        let wrote = !checkpoint.invoices.is_empty() || !checkpoint.payments.is_empty();
        if wrote {
            self.commit(engine, &mut checkpoint)?;
        }
        if ended && in_flight_done {
            self.progress.stage = if invoices && self.progress.full.is_none() {
                Stage::PendingInvoices
            } else if invoices {
                Stage::Payments
            } else {
                Stage::Forwards
            };
        }
        Ok(settled(retry, wrote, ended && in_flight_done))
    }

    pub(super) fn forwards(
        &mut self,
        engine: &mut Engine,
        completion: &LndSyncCompletion,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, LndConnectionError> {
        let connection_id = self.state.connection.id;
        let stored = self.resume(engine)?.forwards;
        let mut cursor = ForwardPageCursor::new(stored.last_timestamp_ns, stored.offset_in_second)
            .map_err(because(LndConnectionError::InvalidConfiguration))?;
        let end_time = u64::try_from(completion.completed_at.seconds())
            .map_err(because(LndConnectionError::InvalidSyncTime))?
            .max(cursor.start_time().saturating_add(1));
        let mut checkpoint = LndCheckpoint::new(connection_id, self.state.settings.network);
        let converter = self.converter();
        let mut ended = false;
        let mut retry = false;
        let mut records = 0_usize;
        while records < RECORDS_PER_CHECKPOINT {
            let Some(Decoded::Forwards { rows, next }) = self.paged(execution, |limit| {
                Ok(Request::ForwardingHistory(
                    ForwardPageRequest::new(cursor, end_time, limit)
                        .map_err(because(LndConnectionError::InvalidConfiguration))?,
                ))
            })?
            else {
                retry = true;
                break;
            };
            if rows.is_empty() {
                ended = true;
                break;
            }
            records = records.saturating_add(rows.len());
            checkpoint
                .forwards
                .extend(crate::connections::archived_record::par_map_in_order(
                    rows,
                    |row| converter.forward(&row),
                ));
            cursor = next;
        }
        if !checkpoint.forwards.is_empty() {
            checkpoint.push_cursor(
                LndForwardCursor {
                    last_timestamp_ns: cursor.last_timestamp_ns(),
                    offset_in_second: cursor.offset_in_second(),
                }
                .entry(),
            );
            self.commit(engine, &mut checkpoint)?;
        }
        let wrote = !checkpoint.forwards.is_empty();
        if ended {
            self.progress.stage = Stage::Transactions;
        }
        Ok(settled(retry, wrote, ended))
    }
}

pub(super) fn settled(retry: bool, wrote: bool, ended: bool) -> Flow {
    if retry {
        Flow::Return(LndSyncProgress::RetryableFailure)
    } else if wrote || !ended {
        Flow::Return(LndSyncProgress::Advanced)
    } else {
        Flow::Continue
    }
}
