#![doc = "Core Lightning paged requests and their answers."]

use super::decode::{DecodeFailure, Decoded, Page, decode};
use super::fetch::Fetched;
use super::{Flow, Stage, after};
use crate::Engine;
use crate::cause::because;
use crate::connections::SyncExecution;
use crate::connections::core_ln::{CoreLnConnectionError, CoreLnSyncProgress, CoreLnSyncSession};
use crate::connections::lightning_records::RECORDS_PER_CHECKPOINT;
use clams_source::cln_rest::{CreatedPageRequest, Request, UpdatedPageRequest};
use clams_source::movements::MovementKind;
use clams_storage_sqlite::{ClnCheckpoint, ClnCursor, ClnStream};

fn request(
    stream: ClnStream,
    start: u64,
    limit: u16,
) -> Result<Request, clams_source::cln_rest::RequestError> {
    Ok(match stream {
        ClnStream::Invoices => Request::ListInvoices(UpdatedPageRequest::new(start, limit)?),
        ClnStream::Payments => Request::ListSendPays(UpdatedPageRequest::new(start, limit)?),
        ClnStream::Forwards => Request::ListForwards(UpdatedPageRequest::new(start, limit)?),
        ClnStream::ChannelMoves => {
            Request::ListChannelMoves(CreatedPageRequest::new(start, limit)?)
        }
        ClnStream::ChainMoves => Request::ListChainMoves(CreatedPageRequest::new(start, limit)?),
    })
}

pub(super) enum Answer {
    Decoded(Decoded),
    Retry,
}

impl CoreLnSyncSession {
    pub(super) fn answer(
        &mut self,
        execution: &mut SyncExecution<'_>,
        request: &Request,
    ) -> Result<Answer, CoreLnConnectionError> {
        let max_bytes = super::super::MAX_RESPONSE_BYTES;
        let name = request.method();
        let body = match self.fetch(execution, request)? {
            Fetched::Body(body) => body,
            Fetched::Failed => return Ok(Answer::Retry),
            Fetched::TooLarge => {
                return Err(CoreLnConnectionError::ResponseTooLarge { request: name });
            }
        };
        decode(self.state.settings.transport, request, &body, max_bytes)
            .map(Answer::Decoded)
            .map_err(|failure| {
                let error = if matches!(failure, DecodeFailure::TooLarge) {
                    CoreLnConnectionError::ResponseTooLarge { request: name }
                } else {
                    CoreLnConnectionError::UnreadableResponse { request: name }
                };
                because(error)(failure)
            })
    }

    pub(super) fn info(
        &mut self,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, CoreLnConnectionError> {
        let Answer::Decoded(Decoded::Info { blockheight }) =
            self.answer(execution, &Request::GetInfo)?
        else {
            return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
        };
        self.progress.tip = blockheight;
        self.progress.stage = Stage::Snapshots;
        Ok(Flow::Return(CoreLnSyncProgress::Advanced))
    }

    fn absorb(checkpoint: &mut ClnCheckpoint, stream: ClnStream, page: &Page) {
        let converter = Self::converter();
        for row in &page.rows {
            match stream {
                ClnStream::Invoices => checkpoint.invoices.extend(converter.invoice(row)),
                ClnStream::Payments => checkpoint.payments.extend(converter.payment(row)),
                ClnStream::Forwards => checkpoint.forwards.push(converter.forward(row)),
                ClnStream::ChannelMoves => checkpoint
                    .channel_moves
                    .push(converter.movement(MovementKind::Channel, row)),
                ClnStream::ChainMoves => checkpoint
                    .chain_moves
                    .push(converter.movement(MovementKind::Chain, row)),
            }
        }
    }

    pub(super) fn stream(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
        stream: ClnStream,
    ) -> Result<Flow, CoreLnConnectionError> {
        let connection_id = self.state.connection.id;
        let mut start = self.resume(engine)?.next_start(stream).max(1);
        let mut checkpoint = ClnCheckpoint::new(connection_id, self.state.settings.network);
        let (mut ended, mut retry, mut wrote) = (false, false, false);
        let mut records = 0_usize;
        while records < RECORDS_PER_CHECKPOINT {
            let built = request(stream, start, super::super::PAGE_SIZE)
                .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
            let Answer::Decoded(Decoded::Page(page)) = self.answer(execution, &built)? else {
                retry = true;
                break;
            };
            if page.rows.is_empty() {
                ended = true;
                break;
            }
            records = records.saturating_add(page.rows.len());
            Self::absorb(&mut checkpoint, stream, &page);
            wrote = true;
            start = page.next_start;
            if !page.full {
                ended = true;
                break;
            }
        }
        if wrote {
            checkpoint.push_cursor(
                ClnCursor {
                    stream,
                    next_start: start,
                }
                .entry(),
            );
            self.commit(engine, &mut checkpoint)?;
        }
        if ended {
            self.progress.stage = after(&self.state.settings, stream);
        }
        Ok(if retry {
            Flow::Return(CoreLnSyncProgress::RetryableFailure)
        } else if wrote || !ended {
            Flow::Return(CoreLnSyncProgress::Advanced)
        } else {
            Flow::Continue
        })
    }
}
