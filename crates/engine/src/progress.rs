#![doc = "Cooperative progress reporting for long-running engine operations."]

use clams_ledger::ConnectionId;

#[doc = "High-level phase of a long-running engine operation."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProgressStage {
    #[doc = "Preparing requests or validating inputs."]
    Preparing,
    #[doc = "Syncing one connection."]
    SyncingConnection,
    #[doc = "Fetching exchange rates."]
    SyncingRates,
    #[doc = "Processing retained sources into journals."]
    ProcessingJournals,
    #[doc = "Publishing the completed operation."]
    Publishing,
    #[doc = "Writing or verifying a database backup."]
    BackingUp,
    #[doc = "Restoring a root from a backup."]
    Restoring,
    #[doc = "Operation finished."]
    Completed,
}

#[doc = "Structured progress update emitted during long-running engine operations."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationProgress {
    #[doc = "Current operation stage."]
    pub stage: ProgressStage,
    #[doc = "Connection currently being processed, when applicable."]
    pub connection_id: Option<ConnectionId>,
    #[doc = "Completed work units in the current stage, when known."]
    pub completed: Option<u64>,
    #[doc = "Total work units in the current stage, when known."]
    pub total: Option<u64>,
    #[doc = "Optional concise status label."]
    pub detail: Option<String>,
}

impl OperationProgress {
    #[doc = "Creates a progress update for `stage`."]
    #[must_use]
    pub const fn new(stage: ProgressStage) -> Self {
        Self {
            stage,
            connection_id: None,
            completed: None,
            total: None,
            detail: None,
        }
    }

    #[doc = "Attaches a connection identity."]
    #[must_use]
    pub const fn with_connection(mut self, connection_id: ConnectionId) -> Self {
        self.connection_id = Some(connection_id);
        self
    }

    #[doc = "Attaches completed and total unit counts."]
    #[must_use]
    pub const fn with_counts(mut self, completed: u64, total: Option<u64>) -> Self {
        self.completed = Some(completed);
        self.total = total;
        self
    }

    #[doc = "Attaches a concise detail string."]
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

#[doc = "Receives progress updates from long-running engine operations."]
pub trait ProgressObserver: Send {
    #[doc = "Called when an operation reaches a new stage or advances within one."]
    fn on_progress(&mut self, progress: &OperationProgress);
}

impl<F> ProgressObserver for F
where
    F: FnMut(&OperationProgress) + Send,
{
    fn on_progress(&mut self, progress: &OperationProgress) {
        self(progress);
    }
}

pub(crate) fn notify(
    observer: &mut Option<&mut dyn ProgressObserver>,
    progress: impl std::borrow::Borrow<OperationProgress>,
) {
    if let Some(observer) = observer.as_deref_mut() {
        observer.on_progress(progress.borrow());
    }
}
