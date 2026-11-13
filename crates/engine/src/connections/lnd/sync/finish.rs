#![doc = "Finishes an LND sync: node info and completion marker."]

use super::{Flow, Stage};
use crate::Engine;
use crate::cause::because;
use crate::connections::SyncExecution;
use crate::connections::lnd::{
    LndConnectionError, LndSyncCompletion, LndSyncProgress, LndSyncSession,
};
use clams_source::lnd_rest::{Request, transaction_mode_for_node_version};
use clams_storage_sqlite::{LndCheckpoint, LndSyncMark};

impl LndSyncSession {
    pub(super) fn info(
        &mut self,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, LndConnectionError> {
        let body = match self.fetch(execution, &Request::GetInfo)? {
            super::fetch::Fetched::Body(body) => body,
            super::fetch::Fetched::TooLarge | super::fetch::Fetched::Failed => {
                return Ok(Flow::Return(LndSyncProgress::RetryableFailure));
            }
        };
        let max_bytes = super::super::MAX_RESPONSE_BYTES;
        let super::decode::Decoded::Info { version } = super::decode::decode(
            self.state.settings.transport,
            &Request::GetInfo,
            &body,
            max_bytes,
        )
        .map_err(because(LndConnectionError::UnreadableResponse {
            request: "GetInfo",
        }))?
        else {
            return Err(LndConnectionError::UnreadableResponse { request: "GetInfo" });
        };
        if self.state.settings.profile.includes_native() {
            self.progress.mode = Some(transaction_mode_for_node_version(&version).map_err(
                because(LndConnectionError::UnreadableResponse { request: "GetInfo" }),
            )?);
        }
        self.progress.stage = Stage::Invoices;
        Ok(Flow::Return(LndSyncProgress::Advanced))
    }

    pub(super) fn finish(
        &mut self,
        engine: &mut Engine,
        completion: &LndSyncCompletion,
    ) -> Result<(), LndConnectionError> {
        if self.progress.finished {
            return Ok(());
        }
        self.progress.finished = true;
        let resume = engine.store.read_lnd_resume(self.state.connection.id)?;
        if resume.completed_at.is_some() && !self.progress.wrote && self.progress.full.is_none() {
            return Ok(());
        }
        let mut checkpoint =
            LndCheckpoint::new(self.state.connection.id, self.state.settings.network);
        checkpoint.completion = Some(LndSyncMark {
            completed_at: u64::try_from(completion.completed_at.seconds())
                .map_err(because(LndConnectionError::InvalidSyncTime))?,
        });
        self.commit(engine, &mut checkpoint)
    }
}
