#![doc = "Fetches Core Lightning pages over REST or commando and classifies failures."]

use super::super::{CoreLnConnectionError, CoreLnSyncSession, types::CoreLnTransportClient};
use crate::connections::SyncExecution;
use clams_source::cln_rest::Request;
use std::time::Instant;

pub(super) enum Fetched {
    Body(Vec<u8>),
    TooLarge,
    Failed,
}

fn failed_rest(error: clams_cln::Error) -> Fetched {
    if matches!(error, clams_cln::Error::ResponseTooLarge) {
        Fetched::TooLarge
    } else {
        Fetched::Failed
    }
}

fn failed_commando(error: clams_cln::CommandoError) -> Fetched {
    if matches!(
        error,
        clams_cln::CommandoError::ResponseTooLarge
            | clams_cln::CommandoError::FragmentTooLarge
            | clams_cln::CommandoError::TooManyFragments
    ) {
        Fetched::TooLarge
    } else {
        Fetched::Failed
    }
}

impl CoreLnSyncSession {
    pub(super) fn fetch(
        &mut self,
        execution: &SyncExecution<'_>,
        request: &Request,
    ) -> Result<Fetched, CoreLnConnectionError> {
        execution.admit(Instant::now())?;
        let deadline = execution.deadline();
        let fetched = match &mut self.client {
            CoreLnTransportClient::Rest(client) => match client.fetch_until(request, deadline) {
                Ok(response) if (200..=299).contains(&response.status) => {
                    Fetched::Body(response.body)
                }
                Ok(_) => Fetched::Failed,
                Err(error) => failed_rest(error),
            },
            CoreLnTransportClient::Commando(client) => {
                match client.fetch_until(*request, super::decode::work_id(request), deadline) {
                    Ok(response) => Fetched::Body(response.body),
                    Err(error) => failed_commando(error),
                }
            }
        };
        Ok(fetched)
    }
}
