#![doc = "Fetches and checkpoints at most one NWC list page per call."]

use super::{NwcConnectionError, NwcSyncSession, config, page, runtime, types::Traversal};
use crate::Engine;
use crate::cause::because;
use crate::connections::NativeSyncProgress;
use crate::connections::{SyncAdmissionError, SyncExecution};
use clams_nwc::relay::{RelayCallRequest, RelayConnectRequest, connect_relay};
use clams_source::nwc::Request;
use clams_storage_sqlite::{
    NwcBackfill, NwcBackfillUpdate, NwcCheckpoint, NwcCursor, NwcTransaction,
};
use std::time::Instant;
use tokio_util::sync::CancellationToken as RelayCancellationToken;

impl NwcSyncSession {
    #[doc = r" Fetches and checkpoints at most one list page, connecting to the relay first when needed."]
    #[doc = r""]
    #[doc = r" The first page of a traversal requests `from` the stored cursor second and pages with"]
    #[doc = r" the wallet service's own `limit` and `offset`. Each page commits its transactions,"]
    #[doc = r" overwriting rows with the service's latest answer; the cursor advances in the commit of"]
    #[doc = r" the last page, and only when the configured page bound did not cut the traversal short."]
    #[doc = r" A failed connection, fetch or decode commits nothing."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects changed bindings, relay failures, provider errors, undecodable pages and"]
    #[doc = r" storage failure."]
    pub fn step(
        &mut self,
        engine: &mut Engine,
        now: clams_source::Timestamp,
        execution: &mut SyncExecution<'_>,
    ) -> Result<NativeSyncProgress, NwcConnectionError> {
        execution.require_source(self.state.connection.id)?;
        if execution.cancellation_token().is_cancelled() {
            return Ok(NativeSyncProgress::Cancelled);
        }
        runtime::ensure_sync_context()?;
        config::NATIVE.recheck(&engine.read()?, &self.state)?;
        if self.finished {
            return Ok(NativeSyncProgress::TraversedPartial);
        }
        let now_unix = positive_unix_seconds(now)?;
        if self.traversal.is_none() {
            self.traversal = Some(begin(engine, &self.state, now_unix, self.full.is_some())?);
        }
        if !self.relay.as_ref().is_some_and(|relay| relay.can_prepare()) {
            self.connect(now_unix, execution)?;
        }
        self.fetch_and_commit(engine, execution)
    }

    fn connect(
        &mut self,
        now_unix: u64,
        execution: &mut SyncExecution<'_>,
    ) -> Result<(), NwcConnectionError> {
        self.relay = None;
        execution.admit(Instant::now())?;
        let selected = config::relay_selection(&self.relay_settings)?;
        let relay_cancel = RelayCancellationToken::new();
        let connect = connect_relay(RelayConnectRequest::new(
            &self.relay_settings,
            &self.credential,
            selected,
            now_unix,
            config::operation_deadline(execution.deadline()),
            &relay_cancel,
            self.proxy.as_ref(),
        ));
        let connected = runtime::drive(
            &self.runtime,
            connect,
            execution.cancellation_token(),
            &relay_cancel,
        );
        match connected {
            Ok(Ok(relay)) => {
                self.relay = Some(Box::new(relay));
                Ok(())
            }
            Ok(Err(failure)) => Err(stopped_or(
                execution,
                NwcConnectionError::RelayConnect(failure.kind()),
            )),
            Err(error) => Err(error),
        }
    }

    fn fetch_and_commit(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
    ) -> Result<NativeSyncProgress, NwcConnectionError> {
        let traversal = self
            .traversal
            .as_ref()
            .ok_or(NwcConnectionError::StaleSession)?;
        let request = page::request(traversal)?;
        execution.admit(Instant::now())?;
        let decoded = self.fetch(request, execution)?;
        let (checkpoint, progress) = self.plan_checkpoint(engine, decoded)?;
        engine.store.write_nwc_checkpoint(&checkpoint)?;
        if progress == NativeSyncProgress::TraversedPartial {
            self.traversal = None;
            self.finished = true;
        }
        Ok(progress)
    }

    fn fetch(
        &mut self,
        request: clams_source::nwc::ListTransactionsRequest,
        execution: &SyncExecution<'_>,
    ) -> Result<page::DecodedPage, NwcConnectionError> {
        let relay = self
            .relay
            .as_mut()
            .ok_or(NwcConnectionError::StaleSession)?;
        let relay_cancel = RelayCancellationToken::new();
        let call = relay.call(RelayCallRequest::new(
            &self.credential,
            Request::ListTransactions(request),
            config::operation_deadline(execution.deadline()),
            &relay_cancel,
        ));
        let called = runtime::drive(
            &self.runtime,
            call,
            execution.cancellation_token(),
            &relay_cancel,
        );
        let completed = match called {
            Ok(Ok(completed)) => completed,
            Ok(Err(failure)) => {
                self.relay = None;
                return Err(stopped_or(
                    execution,
                    NwcConnectionError::RelayCall(failure.kind()),
                ));
            }
            Err(error) => {
                self.relay = None;
                return Err(error);
            }
        };
        page::decode(request, completed.response().plaintext())
    }

    fn plan_checkpoint(
        &mut self,
        engine: &Engine,
        decoded: page::DecodedPage,
    ) -> Result<(NwcCheckpoint, NativeSyncProgress), NwcConnectionError> {
        let connection_id = self.state.connection.id;
        let network = self.reported_network()?;
        let traversal = self
            .traversal
            .as_mut()
            .ok_or(NwcConnectionError::StaleSession)?;
        let rows = &decoded.transactions;
        traversal.newest = traversal
            .newest
            .max(rows.iter().map(|row| row.created_at).max());
        let known = traversal
            .previous
            .as_ref()
            .is_some_and(|cursor| is_fully_known(cursor, rows));
        if !decoded.fills_limit || known {
            let cursor = next_cursor(engine, connection_id, traversal, rows)?;
            return Ok((
                NwcCheckpoint {
                    connection_id,
                    transactions: decoded.transactions,
                    cursor,
                    backfill: NwcBackfillUpdate::Clear,
                    network,
                    full_pass: self.full.as_ref().map(|full| full.pass(true)),
                },
                NativeSyncProgress::TraversedPartial,
            ));
        }
        let returned =
            u64::try_from(rows.len()).map_err(because(NwcConnectionError::InvalidResponse))?;
        traversal.skip = traversal
            .skip
            .checked_add(returned)
            .ok_or(NwcConnectionError::InvalidResponse)?;
        let newest = traversal
            .newest
            .ok_or(NwcConnectionError::InvalidResponse)?;
        Ok((
            NwcCheckpoint {
                connection_id,
                transactions: decoded.transactions,
                cursor: None,
                backfill: match &self.full {
                    Some(_) => NwcBackfillUpdate::Keep,
                    None => NwcBackfillUpdate::Set(NwcBackfill {
                        newest,
                        until: traversal.until,
                        skip: traversal.skip,
                    }),
                },
                network,
                full_pass: self.full.as_ref().map(|full| full.pass(false)),
            },
            NativeSyncProgress::Advanced,
        ))
    }
}

impl NwcSyncSession {
    #[doc = "Makes this session fetch the wallet's whole history again instead of resuming its stored cursor."]
    #[doc = ""]
    #[doc = "The stored cursor and backfill stay until the pass completes; its last page then stores the new"]
    #[doc = "cursor and removes every archived transaction the wallet no longer returned. A pass that stops"]
    #[doc = "early removes nothing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the book's revision cannot be read."]
    pub fn begin_full_resync(&mut self, engine: &Engine) -> Result<(), NwcConnectionError> {
        self.full = Some(crate::connections::full_resync::FullResync::begin(
            &engine.store,
        )?);
        Ok(())
    }

    fn reported_network(&self) -> Result<clams_source::BitcoinNetwork, NwcConnectionError> {
        use clams_source::{BitcoinNetwork, nwc::NwcNetwork};
        let relay = self
            .relay
            .as_ref()
            .ok_or(NwcConnectionError::StaleSession)?;
        Ok(match relay.bootstrap().authorization().network() {
            NwcNetwork::Mainnet => BitcoinNetwork::Bitcoin,
            NwcNetwork::Testnet => BitcoinNetwork::Testnet,
            NwcNetwork::Signet => BitcoinNetwork::Signet,
            NwcNetwork::Regtest => BitcoinNetwork::Regtest,
        })
    }
}

#[doc = "The traversal a sync starts: from the stored cursor and backfill, or from the beginning of the"]
#[doc = "wallet's history for a full resync."]
fn begin(
    engine: &Engine,
    state: &config::ValidatedNwcState,
    now: u64,
    full: bool,
) -> Result<Traversal, NwcConnectionError> {
    let (previous, resumed) = if full {
        (None, None)
    } else {
        (
            engine.store.nwc_cursor(state.connection.id)?,
            engine.store.nwc_backfill(state.connection.id)?,
        )
    };
    let from = previous.as_ref().map_or(0, |cursor| cursor.created_at);
    let (until, skip, newest) = match resumed {
        Some(backfill) => (backfill.until, backfill.skip, Some(backfill.newest)),
        None => (now, 0, previous.as_ref().map(|cursor| cursor.created_at)),
    };
    Ok(Traversal {
        from: from.min(until),
        until,
        skip,
        newest,
        previous,
    })
}

fn is_fully_known(cursor: &NwcCursor, page: &[NwcTransaction]) -> bool {
    !page.is_empty()
        && page
            .iter()
            .all(|row| row.created_at == cursor.created_at && cursor.ids.contains(&row.provider_id))
}

fn next_cursor(
    engine: &Engine,
    connection_id: clams_ledger::ConnectionId,
    traversal: &Traversal,
    last_page: &[NwcTransaction],
) -> Result<Option<NwcCursor>, NwcConnectionError> {
    let Some(newest) = traversal.newest else {
        return Ok(None);
    };
    let rewritten = last_page
        .iter()
        .map(|row| row.provider_id.clone())
        .collect::<Vec<_>>();
    let stored_open = engine
        .store
        .nwc_oldest_open_created_at(connection_id, &rewritten)?;
    let page_open = last_page
        .iter()
        .filter(|row| row.state.is_open())
        .map(|row| row.created_at)
        .min();
    let created_at = [Some(newest), stored_open, page_open]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(newest);
    let mut ids = engine.store.nwc_settled_ids_at(connection_id, created_at)?;
    ids.extend(
        last_page
            .iter()
            .filter(|row| row.created_at == created_at && !row.state.is_open())
            .map(|row| row.provider_id.clone()),
    );
    ids.sort();
    ids.dedup();
    ids.truncate(clams_storage_sqlite::MAX_NWC_CURSOR_IDS);
    Ok(Some(NwcCursor { created_at, ids }))
}

fn stopped_or(execution: &SyncExecution<'_>, error: NwcConnectionError) -> NwcConnectionError {
    execution.time_stop(Instant::now()).map_or(error, |stop| {
        NwcConnectionError::SyncAdmission(SyncAdmissionError::Stopped(stop))
    })
}

fn positive_unix_seconds(now: clams_source::Timestamp) -> Result<u64, NwcConnectionError> {
    let seconds =
        u64::try_from(now.seconds()).map_err(because(NwcConnectionError::InvalidSyncTime))?;
    if seconds == 0 {
        return Err(NwcConnectionError::InvalidSyncTime);
    }
    Ok(seconds)
}
