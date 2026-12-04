#![doc = "Syncs every active connection, running independent provider syncs concurrently while preserving canonical row order."]

use std::collections::VecDeque;
use std::sync::{Mutex, mpsc};
use std::time::Instant;

use super::{
    model::{
        ConnectionSyncError, ConnectionSyncRequest, ConnectionSyncRow, ConnectionSyncSelection,
        ConnectionSyncStatus, ConnectionSyncSummary, FullPassOutcome, SyncRequestReason,
    },
    prepare,
    run::{self, FamilyDriveOutcome},
};
use crate::progress::{OperationProgress, ProgressObserver, ProgressStage, notify};
use crate::{
    Engine,
    connections::{ConnectionDescriptor, SyncExecution, SyncStop},
};
use clams_storage_sqlite::api::ConnectionKind;

const MAX_CONCURRENT_SYNCS: usize = 8;

#[doc = "Syncs each active connection as a one-connection invocation sharing `execution`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = ""]
#[doc = "Returns the selection's error before any connection is prepared."]
pub(super) fn sync_every(
    engine: &mut Engine,
    request: &ConnectionSyncRequest,
    execution: &mut SyncExecution<'_>,
    mut progress: Option<&mut dyn ProgressObserver>,
) -> Result<ConnectionSyncSummary, ConnectionSyncError> {
    let descriptors = prepare::select(engine, request.selection)?;
    let total = u64::try_from(descriptors.len()).unwrap_or(u64::MAX);
    let (parallel, serial) = partition_descriptors(&descriptors);
    let rows = if parallel.len() >= 2 {
        sync_mixed(
            engine,
            request,
            execution,
            &descriptors,
            &parallel,
            &serial,
            &mut progress,
        )
    } else {
        sync_sequential(engine, request, execution, &descriptors, &mut progress)
    };
    let stop_all = rows.iter().rev().find_map(|row| row.stop);
    notify(
        &mut progress,
        OperationProgress::new(ProgressStage::Completed).with_counts(total, Some(total)),
    );
    Ok(ConnectionSyncSummary {
        selected: rows.len(),
        disposition: run::disposition(&rows, stop_all, execution),
        rows,
    })
}

fn partition_descriptors(descriptors: &[ConnectionDescriptor]) -> (Vec<usize>, Vec<usize>) {
    let mut parallel = Vec::new();
    let mut serial = Vec::new();
    for (index, descriptor) in descriptors.iter().enumerate() {
        if can_sync_concurrently(descriptor) {
            parallel.push(index);
        } else {
            serial.push(index);
        }
    }
    (parallel, serial)
}

fn can_sync_concurrently(descriptor: &ConnectionDescriptor) -> bool {
    prepare::has_provider_sync(descriptor) && descriptor.connection.kind != ConnectionKind::Plugin
}

fn sync_sequential(
    engine: &mut Engine,
    request: &ConnectionSyncRequest,
    execution: &mut SyncExecution<'_>,
    descriptors: &[ConnectionDescriptor],
    progress: &mut Option<&mut dyn ProgressObserver>,
) -> Vec<ConnectionSyncRow> {
    let total = u64::try_from(descriptors.len()).unwrap_or(u64::MAX);
    let mut rows = Vec::with_capacity(descriptors.len());
    for (index, descriptor) in descriptors.iter().enumerate() {
        notify(
            progress,
            OperationProgress::new(ProgressStage::SyncingConnection)
                .with_connection(descriptor.connection.id)
                .with_counts(u64::try_from(index).unwrap_or(u64::MAX), Some(total)),
        );
        rows.push(sync_connection(engine, request, descriptor, execution));
    }
    rows
}

fn open_workers(engine: &Engine, count: usize) -> Option<Vec<Engine>> {
    let mut workers = Vec::with_capacity(count);
    for _ in 0..count {
        match engine.open_sync_worker() {
            Ok(worker) => workers.push(worker),
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "falling back to sequential multi-connection sync"
                );
                return None;
            }
        }
    }
    Some(workers)
}

fn sync_mixed(
    engine: &mut Engine,
    request: &ConnectionSyncRequest,
    execution: &mut SyncExecution<'_>,
    descriptors: &[ConnectionDescriptor],
    parallel: &[usize],
    serial: &[usize],
    progress: &mut Option<&mut dyn ProgressObserver>,
) -> Vec<ConnectionSyncRow> {
    let worker_count = parallel.len().min(MAX_CONCURRENT_SYNCS);
    let Some(workers) = open_workers(engine, worker_count) else {
        return sync_sequential(engine, request, execution, descriptors, progress);
    };
    let total = u64::try_from(descriptors.len()).unwrap_or(u64::MAX);
    let mut slots: Vec<Option<ConnectionSyncRow>> = (0..descriptors.len()).map(|_| None).collect();
    let context = ParallelContext {
        request,
        descriptors,
        deadline: execution.deadline(),
        cancellation: execution.cancellation_token(),
    };
    let completed = run_parallel_workers(engine, workers, &context, parallel, &mut slots, progress);
    if let Some(last_index) = parallel.last().copied()
        && let Some(descriptor) = descriptors.get(last_index)
    {
        execution.begin_source(descriptor.connection.id);
    }
    for (offset, &index) in serial.iter().enumerate() {
        if let Some(descriptor) = descriptors.get(index) {
            let done = completed.saturating_add(offset);
            notify(
                progress,
                OperationProgress::new(ProgressStage::SyncingConnection)
                    .with_connection(descriptor.connection.id)
                    .with_counts(u64::try_from(done).unwrap_or(u64::MAX), Some(total)),
            );
            if let Some(slot) = slots.get_mut(index) {
                *slot = Some(sync_connection(engine, request, descriptor, execution));
            }
        }
    }
    slots
        .into_iter()
        .enumerate()
        .filter_map(|(index, slot)| {
            slot.or_else(|| {
                descriptors.get(index).map(|descriptor| {
                    failed_row(engine, descriptor, ConnectionSyncError::Internal, request)
                })
            })
        })
        .collect()
}

struct ParallelContext<'a> {
    request: &'a ConnectionSyncRequest,
    descriptors: &'a [ConnectionDescriptor],
    deadline: Instant,
    cancellation: &'a crate::CancellationToken,
}

fn run_parallel_workers(
    engine: &mut Engine,
    workers: Vec<Engine>,
    context: &ParallelContext<'_>,
    parallel: &[usize],
    slots: &mut [Option<ConnectionSyncRow>],
    progress: &mut Option<&mut dyn ProgressObserver>,
) -> usize {
    let total = u64::try_from(context.descriptors.len()).unwrap_or(u64::MAX);
    let queue = Mutex::new(parallel.iter().copied().collect::<VecDeque<_>>());
    let (tx, rx) = mpsc::channel::<(usize, ConnectionSyncRow)>();
    let mut completed = 0_usize;
    std::thread::scope(|scope| {
        let mut spawned = 0_usize;
        for mut worker in workers {
            let queue = &queue;
            let worker_tx = tx.clone();
            match std::thread::Builder::new()
                .name("clams-sync".to_owned())
                .spawn_scoped(scope, move || {
                    drain_sync_queue(&mut worker, queue, context, &worker_tx);
                }) {
                Ok(_handle) => spawned = spawned.saturating_add(1),
                Err(error) => {
                    tracing::warn!(error = %error, "sync worker thread spawn failed");
                    break;
                }
            }
        }
        if spawned == 0 {
            drain_sync_queue(engine, &queue, context, &tx);
        }
        drop(tx);
        for (index, row) in rx {
            notify(
                progress,
                OperationProgress::new(ProgressStage::SyncingConnection)
                    .with_connection(row.connection_id)
                    .with_counts(u64::try_from(completed).unwrap_or(u64::MAX), Some(total)),
            );
            completed = completed.saturating_add(1);
            if let Some(slot) = slots.get_mut(index) {
                *slot = Some(row);
            }
        }
    });
    completed
}

fn drain_sync_queue(
    worker: &mut Engine,
    queue: &Mutex<VecDeque<usize>>,
    context: &ParallelContext<'_>,
    tx: &mpsc::Sender<(usize, ConnectionSyncRow)>,
) {
    loop {
        let next = match queue.lock() {
            Ok(mut guard) => guard.pop_front(),
            Err(poisoned) => poisoned.into_inner().pop_front(),
        };
        let Some(index) = next else {
            return;
        };
        let Some(descriptor) = context.descriptors.get(index) else {
            continue;
        };
        let mut local_execution = SyncExecution::new(context.deadline, context.cancellation);
        let row = sync_connection(worker, context.request, descriptor, &mut local_execution);
        if tx.send((index, row)).is_err() {
            return;
        }
    }
}

fn sync_connection(
    engine: &mut Engine,
    request: &ConnectionSyncRequest,
    descriptor: &ConnectionDescriptor,
    execution: &mut SyncExecution<'_>,
) -> ConnectionSyncRow {
    let id = descriptor.connection.id;
    if let Some(stop) = execution.time_stop(Instant::now()) {
        return outcome_row(
            engine,
            descriptor,
            (ConnectionSyncStatus::NotAttempted, Some(stop)),
            run::unstarted_pass(request.action),
        );
    }
    let one = ConnectionSyncRequest {
        tor_proxy: request.tor_proxy.clone(),
        selection: ConnectionSyncSelection::One(id),
        action: request.action,
        invocation: request.invocation,
        material_base: request.material_base.clone(),
    };
    match super::sync_one(engine, &one, execution, None) {
        Ok(mut summary) => summary.rows.pop().unwrap_or_else(|| {
            failed_row(engine, descriptor, ConnectionSyncError::Internal, request)
        }),
        Err(ConnectionSyncError::InvalidRequest(SyncRequestReason::ConnectionNotConfigured {
            ..
        })) => outcome_row(
            engine,
            descriptor,
            (ConnectionSyncStatus::Unconfigured, None),
            None,
        ),
        Err(error) => failed_row(engine, descriptor, error, request),
    }
}

fn outcome_row(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    (status, stop): (ConnectionSyncStatus, Option<SyncStop>),
    full_pass: Option<FullPassOutcome>,
) -> ConnectionSyncRow {
    run::finished_row(
        engine,
        descriptor,
        FamilyDriveOutcome {
            authenticated_peer: None,
            status,
            family_detail: None,
            stop,
            error_code: None,
        },
        full_pass,
    )
}

fn failed_row(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    error: ConnectionSyncError,
    request: &ConnectionSyncRequest,
) -> ConnectionSyncRow {
    run::finished_row(
        engine,
        descriptor,
        FamilyDriveOutcome {
            authenticated_peer: None,
            status: ConnectionSyncStatus::Failed,
            family_detail: None,
            stop: None,
            error_code: Some(error),
        },
        run::unstarted_pass(request.action),
    )
}
