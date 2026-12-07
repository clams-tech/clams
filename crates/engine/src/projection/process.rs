#![doc = r" One root-wide, offline journal build and atomic publication."]

use super::{CancellationToken, DirectJournals, Engine, ProjectionError, dirty};
use crate::progress::{OperationProgress, ProgressObserver, ProgressStage, notify};
use clams_ledger::ConnectionId;

mod model;

pub(crate) use model::{ArchivedRecords, ProcessArchivedPlan};
pub use model::{
    JournalSource, JournalSourceCoverage, JournalSourceOutcome, JournalSourcePending,
    JournalSourceStatus, ProcessJournalsReceipt, ProcessJournalsRequest, ProcessPublicationStatus,
};

mod coverage;
mod outcomes;
pub(crate) use outcomes::connection_coverage;
mod publish;
mod retry;
mod sources;

struct CapturedSources<'a> {
    direct: DirectJournals<'a>,
    unit_issues: Vec<clams_journal::artifact::UnitIssue>,
    prepared: sources::Prepared,
}

struct CaptureSourcesInput<'a> {
    engine: &'a Engine,
    read: &'a crate::EngineRead<'a>,
    statement_events: Option<&'a [String]>,
    scope: dirty::Scope,
    lightning_dirty: Option<&'a clams_journal::artifact::DirtyUnits>,
    liquid_dirty: Option<&'a clams_journal::artifact::DirtyUnits>,
    cancellation: &'a CancellationToken,
}

impl Engine {
    #[doc = r" Rebuilds every current journal-capable retained source and publishes one generation,"]
    #[doc = r" unless the active generation already covers the current root revision,"]
    #[doc = r" chart revision and code version and the request is not `full`; then it returns that"]
    #[doc = r" generation as unchanged without writing."]
    #[doc = r""]
    #[doc = r" The operation performs no provider I/O. Source selection, ownership and asset"]
    #[doc = r" authority come from one committed root snapshot. All preparation is staged in"]
    #[doc = r" bounded disk structures and a single root-revision/active-generation compare-and-set"]
    #[doc = r" makes the result visible."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid authority, malformed retained evidence, aggregate resource,"]
    #[doc = r" cancellation, stale snapshot, archive, artifact or storage errors. Failures before"]
    #[doc = r" publication preserve the previous generation."]
    pub fn process_journals(
        &mut self,
        request: &ProcessJournalsRequest,
        cancellation: &CancellationToken,
        mut progress: Option<&mut dyn ProgressObserver>,
    ) -> Result<ProcessJournalsReceipt, ProjectionError> {
        let full = request.full;
        let span = tracing::info_span!("journals_process", full);
        let _entered = span.enter();
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Preparing),
        );
        if !full && let Some(receipt) = retry::unchanged(self)? {
            log_receipt(&receipt);
            notify(
                &mut progress,
                OperationProgress::new(ProgressStage::Completed),
            );
            return Ok(receipt);
        }
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::ProcessingJournals),
        );
        let attempt = self.process_attempt(full, cancellation)?;
        let receipt = if let Some(receipt) = attempt {
            receipt
        } else {
            tracing::info!(
                "incremental plan was narrower than the rebuilt units; processing in full"
            );
            self.process_attempt(true, cancellation)?
                .ok_or(ProjectionError::InvalidRequest(
                    "a full journal process redid fewer units than every unit",
                ))?
        };
        log_receipt(&receipt);
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Completed),
        );
        Ok(receipt)
    }

    #[doc = r" One attempt in one write transaction; `None` when an incremental plan proved narrower than the"]
    #[doc = r" units the build redoes, and the transaction was rolled back."]
    fn process_attempt(
        &mut self,
        full: bool,
        cancellation: &CancellationToken,
    ) -> Result<Option<ProcessJournalsReceipt>, ProjectionError> {
        let bulk = full
            || self
                .read()
                .map_err(ProjectionError::SourceStorage)?
                .active_generation()
                .map_err(ProjectionError::SourceStorage)?
                .is_none();
        if bulk {
            self.store
                .begin_full_process()
                .map_err(ProjectionError::SourceStorage)?;
        } else {
            self.store
                .begin_process()
                .map_err(ProjectionError::SourceStorage)?;
        }
        match self.process_in_transaction(full, cancellation) {
            Ok(Some(receipt)) => {
                self.store
                    .commit_process()
                    .map_err(ProjectionError::SourceStorage)?;
                if bulk {
                    self.store
                        .incremental_vacuum()
                        .map_err(ProjectionError::SourceStorage)?;
                }
                Ok(Some(receipt))
            }
            Ok(None) => {
                self.store
                    .rollback_process()
                    .map_err(ProjectionError::SourceStorage)?;
                Ok(None)
            }
            Err(error) => {
                self.store
                    .rollback_process()
                    .map_err(ProjectionError::SourceStorage)?;
                Err(error)
            }
        }
    }

    fn process_in_transaction(
        &mut self,
        full: bool,
        cancellation: &CancellationToken,
    ) -> Result<Option<ProcessJournalsReceipt>, ProjectionError> {
        let mut scope = {
            let read = self.read().map_err(ProjectionError::SourceStorage)?;
            let root = read.root_info().map_err(ProjectionError::SourceStorage)?;
            let active = read
                .active_generation()
                .map_err(ProjectionError::SourceStorage)?;
            super::dirty::scope(self, active.as_ref(), &root, full)?
        };
        if matches!(scope, dirty::Scope::Full) {
            self.store
                .drop_movement_link_key_index()
                .map_err(ProjectionError::SourceStorage)?;
            self.store
                .clear_all_movements()
                .map_err(ProjectionError::SourceStorage)?;
        }
        self.prepare_onchain_movements(&scope)?;
        self.prepare_record_movements(&scope)?;
        let read = self.read().map_err(ProjectionError::SourceStorage)?;
        let records = scope.close_transfer_links(self, &read)?;
        let lightning_dirty = records.as_ref().map(|records| &records.lightning);
        let statement_events = scope.statement_events()?;
        let captured = capture_sources(CaptureSourcesInput {
            engine: self,
            read: &read,
            statement_events: statement_events.as_deref(),
            scope,
            lightning_dirty,
            liquid_dirty: records.as_ref().map(|records| &records.liquid),
            cancellation,
        })?;
        let Some(placed) = publish::place(
            self,
            publish::PlaceInput {
                captured,
                lightning_dirty,
                statement_events: statement_events.as_deref(),
            },
        )?
        else {
            return Ok(None);
        };
        drop(read);
        publish::run(self, &placed).map(Some)
    }
}

#[doc = r" Logs each source's counts and the generation the call published or kept."]
fn log_receipt(receipt: &ProcessJournalsReceipt) {
    for source in &receipt.sources {
        tracing::info!(
            source = crate::logging::wire_name(source.source),
            connection_id = source.connection_id.map(|id| id.to_string()),
            status = crate::logging::wire_name(source.status),
            record_count = source.record_count,
            journal_count = source.journal_count,
            issue_count = source.issue_count,
            coverage = crate::logging::wire_name(source.coverage),
            pending = crate::logging::wire_name(source.pending),
            "journal source processed"
        );
    }
    tracing::info!(
        publication = crate::logging::wire_name(receipt.publication),
        generation = receipt.published.generation.0,
        issue_count = receipt.published.issue_count,
        "journals processed"
    );
}

fn capture_sources(input: CaptureSourcesInput<'_>) -> Result<CapturedSources<'_>, ProjectionError> {
    let CaptureSourcesInput {
        engine,
        read,
        statement_events,
        scope,
        lightning_dirty,
        liquid_dirty,
        cancellation,
    } = input;
    let mut direct = if matches!(scope, dirty::Scope::Full) {
        DirectJournals::full(&engine.store)?
    } else {
        DirectJournals::incremental(&engine.store)?
    };
    let mut unit_issues = Vec::new();
    super::statement::plan(
        read,
        &mut direct,
        &mut unit_issues,
        statement_events,
        cancellation,
    )?;
    let managed = scope.managed_balance();
    super::managed_balance::plan_exchange(engine, read, &managed, &mut direct, cancellation)?;
    let mut sink = |journal, unit| direct.push(journal, unit);
    super::managed_balance::plan(
        engine,
        read,
        &managed,
        &mut sink,
        &mut unit_issues,
        cancellation,
    )?;
    let mut prepared = sources::prepare(
        sources::Inputs {
            engine,
            read,
            sorter: &mut sink,
            lightning_dirty,
            liquid_dirty,
            cancellation,
        },
        scope,
    )?;
    unit_issues.append(&mut prepared.unit_issues);
    Ok(CapturedSources {
        direct,
        unit_issues,
        prepared,
    })
}

pub(super) fn connection_outcome(
    kind: clams_storage_sqlite::api::ConnectionKind,
    connection_id: ConnectionId,
    configured: bool,
) -> Option<JournalSourceOutcome> {
    let source = match kind {
        clams_storage_sqlite::api::ConnectionKind::Descriptor
        | clams_storage_sqlite::api::ConnectionKind::XPub => JournalSource::Wallet,
        clams_storage_sqlite::api::ConnectionKind::Address => JournalSource::Address,
        clams_storage_sqlite::api::ConnectionKind::CoreLn => JournalSource::CoreLn,
        clams_storage_sqlite::api::ConnectionKind::Lnd => JournalSource::Lnd,
        clams_storage_sqlite::api::ConnectionKind::Nwc => JournalSource::Nwc,
        clams_storage_sqlite::api::ConnectionKind::LiquidDescriptor => JournalSource::Liquid,
        clams_storage_sqlite::api::ConnectionKind::Phoenixd => JournalSource::Phoenixd,
        clams_storage_sqlite::api::ConnectionKind::Plugin => JournalSource::Plugin,
        clams_storage_sqlite::api::ConnectionKind::River
        | clams_storage_sqlite::api::ConnectionKind::Phoenix
        | clams_storage_sqlite::api::ConnectionKind::Custom
        | _ => return None,
    };
    let status = if configured {
        JournalSourceStatus::NotSynced
    } else {
        JournalSourceStatus::NeedsEvidence
    };
    Some(JournalSourceOutcome {
        source,
        connection_id: Some(connection_id),
        status,
        record_count: 0,
        journal_count: 0,
        issue_count: 0,
        coverage: JournalSourceCoverage::None,
        pending: JournalSourcePending::None,
    })
}
