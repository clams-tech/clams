#![doc = r" Bounded record queue and collector thread that finalizes a capture."]
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{CaptureConfig, CollectionReason, FinishOutcome, ProcessReason, Reason, Record};

const QUEUE_CAPACITY: usize = 8_192;
pub(crate) const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FinalizationState {
    Pending,
    TimedOut,
    CommitAuthorized,
    Published,
    PublicationFailed,
}

impl FinalizationState {
    const fn code(self) -> u8 {
        match self {
            Self::Pending => 0,
            Self::TimedOut => 1,
            Self::CommitAuthorized => 2,
            Self::Published => 3,
            Self::PublicationFailed => 4,
        }
    }
}

pub(crate) struct Shared {
    pub(crate) accepting: AtomicBool,
    pub(crate) finish_requested: AtomicBool,
    pub(crate) in_flight: AtomicUsize,
    pub(crate) dropped_records: AtomicU64,
    reasons: AtomicU64,
    finalization: AtomicU8,
}

impl Shared {
    pub(crate) fn new() -> Self {
        Self {
            accepting: AtomicBool::new(true),
            finish_requested: AtomicBool::new(false),
            in_flight: AtomicUsize::new(0),
            dropped_records: AtomicU64::new(0),
            reasons: AtomicU64::new(0),
            finalization: AtomicU8::new(FinalizationState::Pending.code()),
        }
    }

    pub(crate) fn mark_incomplete(&self, reason: Reason) {
        self.reasons.fetch_or(reason_bit(reason), Ordering::Relaxed);
    }

    pub(crate) fn reasons(&self) -> Vec<Reason> {
        Reason::all()
            .filter(|reason| self.reasons.load(Ordering::Relaxed) & reason_bit(*reason) != 0)
            .collect()
    }

    pub(crate) fn dropped_records(&self) -> u64 {
        self.dropped_records.load(Ordering::Relaxed)
    }

    pub(crate) fn record_dropped(&self) {
        if saturating_increment(&self.dropped_records) {
            self.mark_incomplete(Reason::Collection(CollectionReason::CounterOverflow));
        }
    }

    pub(crate) fn is_timed_out(&self) -> bool {
        self.finalization_state() == Some(FinalizationState::TimedOut)
    }

    pub(crate) fn authorize_publication(&self) -> bool {
        self.finalization
            .compare_exchange(
                FinalizationState::Pending.code(),
                FinalizationState::CommitAuthorized.code(),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    pub(crate) fn mark_published(&self) {
        self.finalization
            .store(FinalizationState::Published.code(), Ordering::Release);
    }

    pub(crate) fn mark_publication_failed(&self) {
        self.finalization.store(
            FinalizationState::PublicationFailed.code(),
            Ordering::Release,
        );
    }

    fn finalization_state(&self) -> Option<FinalizationState> {
        match self.finalization.load(Ordering::Acquire) {
            0 => Some(FinalizationState::Pending),
            1 => Some(FinalizationState::TimedOut),
            2 => Some(FinalizationState::CommitAuthorized),
            3 => Some(FinalizationState::Published),
            4 => Some(FinalizationState::PublicationFailed),
            _ => None,
        }
    }

    pub(crate) fn timeout_outcome(&self) -> FinishOutcome {
        loop {
            match self.finalization_state() {
                Some(FinalizationState::Pending) => {
                    if self
                        .finalization
                        .compare_exchange(
                            FinalizationState::Pending.code(),
                            FinalizationState::TimedOut.code(),
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        )
                        .is_ok()
                    {
                        self.mark_incomplete(Reason::Process(ProcessReason::ShutdownTimedOut));
                        return FinishOutcome::TimedOut;
                    }
                }
                Some(FinalizationState::TimedOut) => return FinishOutcome::TimedOut,
                Some(FinalizationState::CommitAuthorized) => {
                    return FinishOutcome::PublicationPending;
                }
                Some(FinalizationState::Published) => return FinishOutcome::Complete,
                Some(FinalizationState::PublicationFailed) | None => {
                    self.mark_incomplete(Reason::Process(ProcessReason::WriterFailed));
                    return FinishOutcome::Incomplete;
                }
            }
        }
    }
}

fn reason_bit(reason: Reason) -> u64 {
    let index = Reason::all().position(|candidate| candidate == reason);
    index.map_or(0, |index| 1_u64 << index)
}

#[doc = r" A cloneable, nonblocking handle for submitting safe diagnostic records."]
#[derive(Clone)]
pub struct Recorder {
    sender: SyncSender<Record>,
    shared: Arc<Shared>,
    started: Instant,
}

impl Recorder {
    #[doc = r" Returns saturated nanoseconds since this collector started."]
    #[must_use]
    pub fn elapsed_ns(&self) -> u64 {
        if let Ok(elapsed) = u64::try_from(self.started.elapsed().as_nanos()) {
            elapsed
        } else {
            self.mark_incomplete(Reason::Collection(CollectionReason::CounterOverflow));
            u64::MAX
        }
    }

    #[doc = r" Attempts to submit one fixed-schema record without waiting for capacity."]
    #[doc = r" Returns `false` when the bounded queue is full, stopped, or unavailable."]
    #[must_use]
    pub fn try_record(&self, record: Record) -> bool {
        if !valid_record(&record) {
            self.shared.record_dropped();
            self.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
            return false;
        }
        if !self.shared.accepting.load(Ordering::Acquire) {
            return false;
        }
        if !try_increment(&self.shared.in_flight) {
            self.shared.record_dropped();
            self.mark_incomplete(Reason::Collection(CollectionReason::CounterOverflow));
            return false;
        }
        if !self.shared.accepting.load(Ordering::Acquire) {
            self.shared.in_flight.fetch_sub(1, Ordering::Release);
            return false;
        }
        let accepted = match self.sender.try_send(record) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                self.shared.record_dropped();
                self.mark_incomplete(Reason::Collection(CollectionReason::QueueFull));
                false
            }
            Err(TrySendError::Disconnected(_)) => {
                self.shared.record_dropped();
                self.mark_incomplete(Reason::Process(ProcessReason::WriterFailed));
                false
            }
        };
        self.shared.in_flight.fetch_sub(1, Ordering::Release);
        accepted
    }

    #[doc = r" Marks the capture incomplete using a safe, fixed reason code."]
    pub fn mark_incomplete(&self, reason: Reason) {
        self.shared.mark_incomplete(reason);
    }
}

fn valid_record(record: &Record) -> bool {
    match record {
        Record::SpanClosed { .. }
        | Record::ResourceSample {
            cpu_percent: None, ..
        } => true,
        Record::ResourceSample {
            cpu_percent: Some(value),
            ..
        } => value.is_finite() && *value >= 0.0,
    }
}

fn saturating_increment(value: &AtomicU64) -> bool {
    value
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .is_err()
}

fn try_increment(value: &AtomicUsize) -> bool {
    value
        .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            current.checked_add(1)
        })
        .is_ok()
}

#[doc = r" Owns one bounded capture writer and its shutdown lifecycle."]
pub struct Collector {
    recorder: Recorder,
    done: Option<Receiver<FinishOutcome>>,
    worker: Option<JoinHandle<()>>,
    finished: bool,
}

impl Collector {
    #[doc = r" Starts a detached diagnostic writer without performing filesystem I/O here."]
    #[must_use]
    pub fn start(config: CaptureConfig) -> Self {
        let (sender, receiver) = mpsc::sync_channel(QUEUE_CAPACITY);
        let (done_sender, done) = mpsc::channel();
        let shared = Arc::new(Shared::new());
        let writer_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("clams-diagnostics".to_owned())
            .spawn(move || {
                let run = panic::catch_unwind(AssertUnwindSafe(|| {
                    crate::writer::run(&config, receiver, writer_shared.as_ref())
                }));
                let outcome = match run {
                    Ok(outcome) => outcome,
                    Err(payload) => {
                        drop(payload);
                        writer_shared.mark_incomplete(Reason::Process(ProcessReason::WriterFailed));
                        FinishOutcome::Unavailable(Reason::Process(ProcessReason::WriterFailed))
                    }
                };
                let _send_result = done_sender.send(outcome);
            });
        let (done, worker) = if let Ok(worker) = worker {
            (Some(done), Some(worker))
        } else {
            shared.mark_incomplete(Reason::Process(ProcessReason::WriterSpawnFailed));
            (None, None)
        };
        Self {
            recorder: Recorder {
                sender,
                shared,
                started: Instant::now(),
            },
            done,
            worker,
            finished: false,
        }
    }

    #[doc = r" Returns a cloneable handle for submitting diagnostic records."]
    #[must_use]
    pub fn recorder(&self) -> Recorder {
        self.recorder.clone()
    }

    #[doc = r" Stops accepting records and waits at most two seconds for finalization."]
    #[must_use]
    pub fn finish(mut self) -> FinishOutcome {
        self.finished = true;
        self.request_stop();
        let Some(done) = self.done.take() else {
            return FinishOutcome::Unavailable(Reason::Process(ProcessReason::WriterSpawnFailed));
        };
        match done.recv_timeout(SHUTDOWN_TIMEOUT) {
            Ok(outcome) => {
                drop(self.worker.take());
                outcome
            }
            Err(mpsc::RecvTimeoutError::Timeout) => self.recorder.shared.timeout_outcome(),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                FinishOutcome::Unavailable(Reason::Process(ProcessReason::WriterFailed))
            }
        }
    }

    fn request_stop(&self) {
        self.recorder
            .shared
            .accepting
            .store(false, Ordering::Release);
        self.recorder
            .shared
            .finish_requested
            .store(true, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        if !self.finished {
            self.recorder
                .shared
                .mark_incomplete(Reason::Process(ProcessReason::ShutdownTimedOut));
            self.request_stop();
        }
    }
}
