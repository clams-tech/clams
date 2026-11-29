#![doc = r" Bounded catalogue traversal and source-family preparation."]

mod bitcoin;
mod context;
mod lightning;

use super::outcomes;
use crate::projection;
use crate::projection::{CancellationToken, ProjectionError, PushJournal};
use crate::{Engine, EngineRead};
use clams_storage_sqlite::api::catalogue::ConnectionConfigurationRecord;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, PageLimit};
use std::collections::BTreeMap;

pub(super) struct Inputs<'a> {
    pub engine: &'a Engine,
    pub read: &'a EngineRead<'a>,
    pub sorter: &'a mut PushJournal<'a>,
    #[doc = r" The Lightning record units a build redoes; `None` when it redoes every unit."]
    pub lightning_dirty: Option<&'a clams_journal::artifact::DirtyUnits>,
    #[doc = r" The Liquid transaction units a build redoes; `None` when it redoes every unit."]
    pub liquid_dirty: Option<&'a clams_journal::artifact::DirtyUnits>,
    pub cancellation: &'a CancellationToken,
}

pub(super) struct Prepared {
    #[doc = r" The units an incremental build redoes, widened by on-chain planning; `None` when every unit is redone."]
    pub(super) dirty: Option<clams_journal::artifact::DirtyUnits>,
    #[doc = r" The units the scope reaches under `contexts`, before on-chain planning widened them; `None` when"]
    #[doc = r" every unit is redone."]
    pub(super) scope_units: Option<clams_journal::artifact::DirtyUnits>,
    pub(super) unit_issues: Vec<clams_journal::artifact::UnitIssue>,
    pub(super) contexts: Vec<clams_journal::artifact::SourceContext>,
    #[doc = r" The hash-group units Lightning planning redid; empty when it redid every unit."]
    pub(super) lightning_hash_units: Vec<(i64, Vec<u8>)>,
}

struct State<'a> {
    input: Inputs<'a>,
    scope: Option<projection::dirty::Scope>,
    selection: outcomes::Selection,
    lightning: projection::lightning_units::Members,
    unit_issues: Vec<clams_journal::artifact::UnitIssue>,
    lightning_hash_units: Vec<(i64, Vec<u8>)>,
    bitcoin_sources: Vec<projection::process_bitcoin::Source>,
    lnd_bitcoin_sources: Vec<projection::process_bitcoin::Source>,
    eligible_bitcoin_wallets: BTreeMap<String, Vec<clams_bitcoin::archive::ArchiveSourceWallet>>,
}

pub(super) fn prepare(
    input: Inputs<'_>,
    scope: projection::dirty::Scope,
) -> Result<Prepared, ProjectionError> {
    let selection = outcomes::select(input.engine, input.read)?;
    let lightning = projection::lightning_units::Members::new(
        crate::chart_edit::read_chart(input.read).map_err(ProjectionError::SourceStorage)?,
    );
    let mut state = State {
        input,
        scope: Some(scope),
        selection,
        lightning,
        unit_issues: Vec::new(),
        lightning_hash_units: Vec::new(),
        bitcoin_sources: Vec::new(),
        lnd_bitcoin_sources: Vec::new(),
        eligible_bitcoin_wallets: BTreeMap::new(),
    };
    let mut cursor = None;
    loop {
        let page = state
            .input
            .read
            .connection_descriptors(cursor.as_ref(), PageLimit::default())
            .map_err(ProjectionError::SourceStorage)?;
        for descriptor in page.items {
            state.visit(&descriptor)?;
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    state.finish_lightning()?;
    state.finish()
}

impl State<'_> {
    fn has_core_ln_native_history(
        &self,
        id: clams_ledger::ConnectionId,
        configuration: Option<&ConnectionConfigurationRecord>,
    ) -> Result<bool, ProjectionError> {
        let configured = configuration
            .and_then(|record| record.configuration.settings.as_ref())
            .is_some_and(|settings| {
                matches!(
                    settings,
                    clams_storage_sqlite::api::catalogue::ConnectionSettings::CoreLn(_)
                )
            });
        let resume = self
            .input
            .engine
            .store
            .read_cln_resume(id)
            .map_err(ProjectionError::SourceStorage)?;
        if resume.completed_at.is_some() {
            return Ok(configured);
        }
        let has_network = configured
            || self
                .input
                .engine
                .store
                .stored_bitcoin_network(id)
                .map_err(ProjectionError::SourceStorage)?
                .is_some();
        if !has_network {
            return Ok(false);
        }
        self.input
            .engine
            .store
            .has_node_archive_records(id)
            .map_err(ProjectionError::SourceStorage)
    }

    fn visit(
        &mut self,
        descriptor: &crate::connections::ConnectionDescriptor,
    ) -> Result<(), ProjectionError> {
        if self.input.cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        if descriptor.connection.state != ConnectionState::Active {
            return Ok(());
        }
        let kind = descriptor.connection.kind;
        let id = descriptor.connection.id;
        let configuration = descriptor.configuration.as_ref();
        let configured =
            configuration.is_some_and(|record| record.configuration.settings.is_some());
        self.include_eligible_bitcoin_wallet(descriptor)?;
        self.include_lnd_bitcoin_source(kind, id)?;
        if configuration.is_none() {
            if kind == ConnectionKind::CoreLn && self.has_core_ln_native_history(id, None)? {
                self.bitcoin_sources
                    .push(projection::process_bitcoin::Source::capture(
                        self.input.engine,
                        id,
                        kind,
                    )?);
            }
            return self.lightning_member(descriptor);
        }
        if matches!(
            kind,
            ConnectionKind::Descriptor | ConnectionKind::XPub | ConnectionKind::Address
        ) {
            return self.include_wallet_source(kind, id);
        }
        if kind == ConnectionKind::LiquidDescriptor && configured {
            return self.include_liquid_source(id);
        }
        if kind == ConnectionKind::CoreLn && self.has_core_ln_native_history(id, configuration)? {
            self.bitcoin_sources
                .push(projection::process_bitcoin::Source::capture(
                    self.input.engine,
                    id,
                    kind,
                )?);
        }
        self.lightning_member(descriptor)?;
        Ok(())
    }

    fn include_wallet_source(
        &mut self,
        kind: ConnectionKind,
        id: clams_ledger::ConnectionId,
    ) -> Result<(), ProjectionError> {
        if outcomes::wallet_state(self.input.engine, kind, id)?.is_some() {
            self.bitcoin_sources
                .push(projection::process_bitcoin::Source::capture(
                    self.input.engine,
                    id,
                    kind,
                )?);
        }
        Ok(())
    }

    fn include_liquid_source(
        &mut self,
        id: clams_ledger::ConnectionId,
    ) -> Result<(), ProjectionError> {
        let issues = projection::process_liquid::prepare(
            self.input.engine,
            id,
            self.input.sorter,
            self.input.cancellation,
            self.input.liquid_dirty,
        )?;
        self.unit_issues.extend(issues);
        Ok(())
    }

    fn include_eligible_bitcoin_wallet(
        &mut self,
        descriptor: &crate::connections::ConnectionDescriptor,
    ) -> Result<(), ProjectionError> {
        if let Some((network, wallet)) =
            projection::process_bitcoin::eligible_wallet_scope(self.input.engine, descriptor)?
        {
            self.eligible_bitcoin_wallets
                .entry(network)
                .or_default()
                .push(wallet);
        }
        Ok(())
    }

    fn include_lnd_bitcoin_source(
        &mut self,
        kind: ConnectionKind,
        connection_id: clams_ledger::ConnectionId,
    ) -> Result<(), ProjectionError> {
        if kind == ConnectionKind::Lnd
            && let Some(source) =
                projection::process_bitcoin::Source::capture_lnd(self.input.engine, connection_id)?
        {
            self.lnd_bitcoin_sources.push(source);
        }
        Ok(())
    }
}
