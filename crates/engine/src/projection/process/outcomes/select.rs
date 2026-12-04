#![doc = r" Which sources a journal process has, with the status and coverage their configuration and sync state give."]

mod lightning;

use crate::projection::process::{
    JournalSource, JournalSourceCoverage, JournalSourceOutcome, JournalSourcePending,
    JournalSourceStatus, ProcessArchivedPlan, connection_outcome,
};
use crate::projection::process_bitcoin::Source;
use crate::projection::process_liquid::{self, Readiness, Resolved};
use crate::projection::statement::history_coverage;
use crate::{Engine, EngineRead, ProjectionError};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};

#[doc = r" How a source's Lightning records are counted."]
pub(super) enum Records {
    None,
    Archive(Box<ProcessArchivedPlan>),
    Nwc,
    Phoenixd,
    Plugin,
}

#[doc = r" The on-chain half of a source."]
pub(super) enum Bitcoin {
    Source(Box<Source>),
    CoreLnNative,
    Counted,
}

pub(super) struct Row {
    pub(super) outcome: JournalSourceOutcome,
    pub(super) records: Records,
    pub(super) bitcoin: Option<Bitcoin>,
    pub(super) liquid: Option<Box<Resolved>>,
}

impl Row {
    fn fixed(outcome: JournalSourceOutcome) -> Self {
        Self {
            outcome,
            records: Records::None,
            bitcoin: None,
            liquid: None,
        }
    }

    fn new(source: JournalSource, id: ConnectionId, coverage: JournalSourceCoverage) -> Self {
        Self::fixed(JournalSourceOutcome {
            source,
            connection_id: Some(id),
            status: JournalSourceStatus::Journaled,
            record_count: 0,
            journal_count: 0,
            issue_count: 0,
            coverage,
            pending: JournalSourcePending::None,
        })
    }
}

pub(in crate::projection::process) struct Selection {
    pub(super) statement_connections: Vec<ConnectionId>,
    pub(super) rows: Vec<Row>,
}

impl Selection {
    pub(super) fn select(engine: &Engine, read: &EngineRead<'_>) -> Result<Self, ProjectionError> {
        let events = engine
            .store
            .statement_event_count()
            .map_err(ProjectionError::SourceStorage)?;
        let statements = Row::fixed(JournalSourceOutcome {
            source: JournalSource::Statements,
            connection_id: None,
            status: JournalSourceStatus::Journaled,
            record_count: events,
            journal_count: 0,
            issue_count: 0,
            coverage: history_coverage(events),
            pending: JournalSourcePending::None,
        });
        let mut selection = Self {
            statement_connections: Vec::new(),
            rows: vec![statements],
        };
        let mut cursor = None;
        loop {
            let page = read
                .connection_descriptors(
                    cursor.as_ref(),
                    clams_storage_sqlite::api::PageLimit::default(),
                )
                .map_err(ProjectionError::SourceStorage)?;
            for descriptor in &page.items {
                selection.visit(engine, read, descriptor)?;
            }
            cursor = page.next;
            if cursor.is_none() {
                break;
            }
        }
        if let Some((_, sources)) = selection.rows.split_first_mut() {
            sources.sort_by_key(|row| row.outcome.connection_id);
        }
        Ok(selection)
    }

    fn visit(
        &mut self,
        engine: &Engine,
        read: &EngineRead<'_>,
        descriptor: &crate::connections::ConnectionDescriptor,
    ) -> Result<(), ProjectionError> {
        let (kind, id) = (descriptor.connection.kind, descriptor.connection.id);
        if kind == ConnectionKind::Custom
            && descriptor.connection.state == ConnectionState::Active
            && let Some(row) = lightning::csv(engine, read, descriptor)?
        {
            self.statement_connections.push(id);
            self.rows.push(row);
            return Ok(());
        }
        if posts_statements(descriptor) {
            self.statement_connections.push(id);
            return Ok(());
        }
        if descriptor.connection.state != ConnectionState::Active {
            return Ok(());
        }
        let settings = descriptor
            .configuration
            .as_ref()
            .and_then(|record| record.configuration.settings.as_ref());
        let configured = settings.is_some();
        let row = eligible(engine, read, kind, id, settings)?;
        match row {
            Some(row) => self.rows.push(row),
            None => self
                .rows
                .extend(connection_outcome(kind, id, configured).map(Row::fixed)),
        }
        Ok(())
    }
}

#[doc = r" Whether the connection's journals come from imported statements, so the statements row covers"]
#[doc = r" it and it has no native-source row: a Phoenixd connection configured for native sync cannot"]
#[doc = r" import statements, so its journals are its own."]
fn posts_statements(descriptor: &crate::connections::ConnectionDescriptor) -> bool {
    let settings = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref());
    match descriptor.connection.kind {
        ConnectionKind::River | ConnectionKind::Phoenix | ConnectionKind::Custom => true,
        ConnectionKind::Phoenixd => !matches!(settings, Some(ConnectionSettings::Phoenixd(_))),
        ConnectionKind::Descriptor
        | ConnectionKind::XPub
        | ConnectionKind::Address
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::CoreLn
        | ConnectionKind::Lnd
        | ConnectionKind::Nwc
        | ConnectionKind::Plugin
        | _ => false,
    }
}

fn eligible(
    engine: &Engine,
    read: &EngineRead<'_>,
    kind: ConnectionKind,
    id: ConnectionId,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<Row>, ProjectionError> {
    match kind {
        ConnectionKind::Descriptor | ConnectionKind::XPub | ConnectionKind::Address
            if settings.is_some() =>
        {
            wallet(engine, kind, id)
        }
        ConnectionKind::LiquidDescriptor if settings.is_some() => liquid(read, id),
        ConnectionKind::CoreLn => lightning::core_ln(engine, read, id, settings),
        ConnectionKind::Lnd => lightning::lnd(engine, read, id, settings),
        ConnectionKind::Nwc => nwc(engine, id, settings),
        ConnectionKind::Phoenixd => phoenixd(engine, id, settings),
        ConnectionKind::Plugin => plugin(engine, id, settings),
        ConnectionKind::Descriptor
        | ConnectionKind::XPub
        | ConnectionKind::Address
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::LiquidDescriptor
        | _ => Ok(None),
    }
}

#[doc = r" Retained history state of a wallet or address archive."]
pub(in crate::projection::process) enum WalletArchiveState {
    #[doc = r" A live scan reached its natural end."]
    Complete,
    #[doc = r" A live scan stopped before finishing."]
    UnfinishedSync,
    #[doc = r" Offline imported transactions exist without a live scan."]
    OfflineImport,
}

#[doc = r" The archive state of a wallet or address a journal process can read, absent when it has none"]
#[doc = r" yet; an address archive is read only once its live scan finished or it holds imported CSV rows."]
pub(in crate::projection::process) fn wallet_state(
    engine: &Engine,
    kind: ConnectionKind,
    id: ConnectionId,
) -> Result<Option<WalletArchiveState>, ProjectionError> {
    let state = engine
        .store
        .load_scan_frontier(id)
        .map_err(ProjectionError::SourceStorage)?
        .map(|stored| match stored.frontier.coverage {
            clams_storage_sqlite::Coverage::Complete => WalletArchiveState::Complete,
            clams_storage_sqlite::Coverage::Partial => WalletArchiveState::UnfinishedSync,
        })
        .filter(|state| {
            kind != ConnectionKind::Address || matches!(state, WalletArchiveState::Complete)
        });
    if state.is_some() {
        return Ok(state);
    }
    Ok(
        crate::onchain_csv::has_statement_transactions(&engine.store, id)
            .map_err(ProjectionError::SourceStorage)?
            .then_some(WalletArchiveState::OfflineImport),
    )
}

fn wallet(
    engine: &Engine,
    kind: ConnectionKind,
    id: ConnectionId,
) -> Result<Option<Row>, ProjectionError> {
    let Some(state) = wallet_state(engine, kind, id)? else {
        return Ok(None);
    };
    let source = Source::capture(engine, id, kind)?;
    let family = if kind == ConnectionKind::Address {
        JournalSource::Address
    } else {
        JournalSource::Wallet
    };
    let (coverage, pending) = match state {
        WalletArchiveState::Complete if source.scope.transaction_history_complete => {
            (JournalSourceCoverage::Complete, JournalSourcePending::None)
        }
        WalletArchiveState::Complete => {
            (JournalSourceCoverage::Partial, JournalSourcePending::None)
        }
        WalletArchiveState::UnfinishedSync => (
            JournalSourceCoverage::Partial,
            JournalSourcePending::UnfinishedSync,
        ),
        WalletArchiveState::OfflineImport => {
            (JournalSourceCoverage::Unknown, JournalSourcePending::None)
        }
    };
    let mut row = Row::new(family, id, coverage);
    row.outcome.pending = pending;
    row.outcome.status = row.outcome.pending.status(false);
    row.bitcoin = Some(Bitcoin::Source(Box::new(source)));
    Ok(Some(row))
}

fn liquid(read: &EngineRead<'_>, id: ConnectionId) -> Result<Option<Row>, ProjectionError> {
    let mut row = Row::new(JournalSource::Liquid, id, JournalSourceCoverage::None);
    match process_liquid::readiness(read, id)? {
        Readiness::Missing(status) => row.outcome.status = status,
        Readiness::Unfinished(resolved) => {
            row.outcome.coverage = JournalSourceCoverage::Partial;
            row.outcome.pending = JournalSourcePending::UnfinishedSync;
            row.outcome.status = row.outcome.pending.status(false);
            row.liquid = Some(resolved);
        }
        Readiness::Imported(resolved) => {
            row.outcome.coverage = JournalSourceCoverage::Unknown;
            row.liquid = Some(resolved);
        }
        Readiness::Ready(resolved) => {
            row.outcome.coverage = JournalSourceCoverage::Complete;
            row.liquid = Some(resolved);
        }
    }
    Ok(Some(row))
}

#[doc = r" A configured plugin connection with a stored cursor; its history is complete once the plugin has"]
#[doc = r" returned a last page, which is when the cursor is stored."]
fn plugin(
    engine: &Engine,
    id: ConnectionId,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<Row>, ProjectionError> {
    let Some(ConnectionSettings::Plugin(_)) = settings else {
        return Ok(None);
    };
    if engine
        .store
        .source_cursor(id, clams_storage_sqlite::PLUGIN_STREAM)
        .map_err(ProjectionError::SourceStorage)?
        .is_none()
    {
        return Ok(None);
    }
    let mut row = Row::new(JournalSource::Plugin, id, JournalSourceCoverage::Complete);
    row.records = Records::Plugin;
    Ok(Some(row))
}

fn nwc(
    engine: &Engine,
    id: ConnectionId,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<Row>, ProjectionError> {
    let Some(ConnectionSettings::Nwc(_)) = settings else {
        return Ok(None);
    };
    let store = &engine.store;
    if store
        .nwc_transaction_count(id)
        .map_err(ProjectionError::SourceStorage)?
        == 0
    {
        return Ok(None);
    }
    let mut row = Row::new(JournalSource::Nwc, id, JournalSourceCoverage::Partial);
    if store
        .nwc_cursor(id)
        .map_err(ProjectionError::SourceStorage)?
        .is_some()
        && store
            .nwc_backfill(id)
            .map_err(ProjectionError::SourceStorage)?
            .is_none()
    {
        row.outcome.coverage = JournalSourceCoverage::Complete;
    }
    row.records = Records::Nwc;
    Ok(Some(row))
}

fn phoenixd(
    engine: &Engine,
    id: ConnectionId,
    settings: Option<&ConnectionSettings>,
) -> Result<Option<Row>, ProjectionError> {
    let Some(ConnectionSettings::Phoenixd(_)) = settings else {
        return Ok(None);
    };
    if engine
        .store
        .phoenixd_payment_count(id)
        .map_err(ProjectionError::SourceStorage)?
        == 0
    {
        return Ok(None);
    }
    let mut row = Row::new(JournalSource::Phoenixd, id, JournalSourceCoverage::Partial);
    row.records = Records::Phoenixd;
    Ok(Some(row))
}

pub(crate) fn connection_coverage(
    read: &EngineRead<'_>,
    id: ConnectionId,
) -> Result<JournalSourceCoverage, ProjectionError> {
    let Some(descriptor) = read
        .connection_descriptor(id)
        .map_err(ProjectionError::SourceStorage)?
    else {
        return Ok(JournalSourceCoverage::None);
    };
    if descriptor.connection.kind == ConnectionKind::Custom {
        return Ok(lightning::csv(read.engine(), read, &descriptor)?
            .map_or(JournalSourceCoverage::None, |row| row.outcome.coverage));
    }
    let settings = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref());
    Ok(eligible(
        read.engine(),
        read,
        descriptor.connection.kind,
        id,
        settings,
    )?
    .map_or(JournalSourceCoverage::None, |row| row.outcome.coverage))
}
