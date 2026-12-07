#![doc = "Core Lightning paged requests and their answers."]

use super::decode::{DecodeFailure, Decoded, Page, decode};
use super::fetch::Fetched;
use super::{Flow, SnapshotStage, Stage, after};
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
    TooLarge,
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
            Fetched::TooLarge => return Ok(Answer::TooLarge),
        };
        match decode(self.state.settings.transport, request, &body, max_bytes) {
            Ok(decoded) => Ok(Answer::Decoded(decoded)),
            Err(DecodeFailure::TooLarge) => Ok(Answer::TooLarge),
            Err(failure) => Err(because(CoreLnConnectionError::UnreadableResponse {
                request: name,
            })(failure)),
        }
    }

    pub(super) fn info(
        &mut self,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, CoreLnConnectionError> {
        match self.answer(execution, &Request::GetInfo)? {
            Answer::Decoded(Decoded::Info {
                id,
                network,
                blockheight,
            }) => {
                if id != self.state.settings.node_id {
                    return Err(CoreLnConnectionError::NodeIdentityMismatch);
                }
                if network != self.state.settings.network {
                    return Err(CoreLnConnectionError::NodeNetworkMismatch {
                        expected: self.state.settings.network.to_core_arg(),
                        actual: network.to_core_arg(),
                    });
                }
                self.progress.tip = blockheight;
                self.progress.stage = Stage::Snapshots(SnapshotStage::WalletOutputs);
                Ok(Flow::Return(CoreLnSyncProgress::Advanced))
            }
            Answer::TooLarge => Err(CoreLnConnectionError::ResponseTooLarge {
                request: Request::GetInfo.method(),
            }),
            Answer::Decoded(_) | Answer::Retry => {
                Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure))
            }
        }
    }

    fn absorb(checkpoint: &mut ClnCheckpoint, stream: ClnStream, page: Page) {
        let converter = Self::converter();
        let rows = page.rows;
        match stream {
            ClnStream::Invoices => {
                for invoice in crate::connections::archived_record::par_map_in_order(rows, |row| {
                    converter.invoice(&row)
                }) {
                    checkpoint.invoices.extend(invoice);
                }
            }
            ClnStream::Payments => {
                for payment in crate::connections::archived_record::par_map_in_order(rows, |row| {
                    converter.payment(&row)
                }) {
                    checkpoint.payments.extend(payment);
                }
            }
            ClnStream::Forwards => {
                checkpoint
                    .forwards
                    .extend(crate::connections::archived_record::par_map_in_order(
                        rows,
                        |row| converter.forward(&row),
                    ));
            }
            ClnStream::ChannelMoves => {
                checkpoint.channel_moves.extend(
                    crate::connections::archived_record::par_map_in_order(rows, |row| {
                        converter.movement(MovementKind::Channel, &row)
                    }),
                );
            }
            ClnStream::ChainMoves => {
                checkpoint.chain_moves.extend(
                    crate::connections::archived_record::par_map_in_order(rows, |row| {
                        converter.movement(MovementKind::Chain, &row)
                    }),
                );
            }
        }
    }

    fn fetch_page(
        &mut self,
        execution: &mut SyncExecution<'_>,
        stream: ClnStream,
        start: u64,
    ) -> Result<Option<Page>, CoreLnConnectionError> {
        loop {
            let built = request(stream, start, self.progress.page_limit)
                .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
            match self.answer(execution, &built)? {
                Answer::Decoded(Decoded::Page(page)) => return Ok(Some(page)),
                Answer::Decoded(_) | Answer::Retry => return Ok(None),
                Answer::TooLarge => {
                    let smaller = self.progress.page_limit / 2;
                    if smaller == 0 {
                        return Err(CoreLnConnectionError::ResponseTooLarge {
                            request: built.method(),
                        });
                    }
                    self.progress.page_limit = smaller;
                }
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
            let Some(page) = self.fetch_page(execution, stream, start)? else {
                retry = true;
                break;
            };
            if page.rows.is_empty() {
                ended = true;
                break;
            }
            records = records.saturating_add(page.rows.len());
            let next_start = page.next_start;
            let full = page.full;
            Self::absorb(&mut checkpoint, stream, page);
            wrote = true;
            start = next_start;
            if !full {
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
            self.progress.stage = after(stream);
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
