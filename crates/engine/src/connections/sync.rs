#![doc = "Generic connection sync orchestration: selects sources, drives each family and reports typed outcomes."]

mod every;
pub(in crate::connections) mod failure;
mod lightning;
mod material;
mod model;
mod native;
mod onchain;
mod plugin;
mod prepare;
mod run;

pub use model::*;

use crate::progress::{OperationProgress, ProgressObserver, ProgressStage, notify};
use crate::{Engine, connections::SyncExecution};

impl Engine {
    #[doc = "Preflights and advances one bounded connection-sync invocation.\n\nThe request selects one active connection or the canonical active catalogue set. Every active connection is synced in turn as its own one-connection invocation sharing this execution: a connection whose preparation or sync fails becomes a failed row and the rest still run, an unconfigured connection is reported unconfigured, and a connection not reached before the deadline or cancellation is reported not attempted with its stop. It carries explicit action, invocation identity and time, and selection and step bounds. This operation derives no ownership or accounting authority.\n\nThe original caller-owned execution supplies the deadline, cancellation token, and method/transition budgets for every selected source. A reused execution with an active source is rejected without changing its usage. Each one-connection invocation is prepared from one captured catalogue view and uses the credentials saved by connection add or configure; a Bitcoin Core RPC cookie is read once within its byte limit. A connection without its saved credentials fails with `RuntimeAccessRequired`. NWC and LNC credentials are saved again only after their source completes with accepted read-only authority; LNC also retains the authenticated Noise peer for subsequent KK sessions. Live source bindings are rechecked after preflight and before the first provider or durable effect.\n\nRows and selected counts are bounded by the request's validated limits and returned in canonical connection order. Generic serialization omits typed family detail and never includes credentials. Coverage remains partial or not observed.\n\n# Errors\n\nReturns a closed, secret-free error when request preparation fails or a selected source is stale at the final pre-effect recheck. For every active connection, only selection errors are returned this way. Once execution starts, provider, evidence, and storage outcomes are represented by per-source rows with actual shared usage; they are not returned as top-level errors.\n"]
    pub fn sync_connections(
        &mut self,
        request: &ConnectionSyncRequest,
        execution: &mut SyncExecution<'_>,
        mut progress: Option<&mut dyn ProgressObserver>,
    ) -> Result<ConnectionSyncSummary, ConnectionSyncError> {
        if execution.current_source().is_some() {
            return Err(ConnectionSyncError::InvalidRequest(
                crate::connections::SyncRequestReason::ExecutionInUse,
            ));
        }
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Preparing),
        );
        match request.selection {
            ConnectionSyncSelection::One(_) => sync_one(self, request, execution, progress),
            ConnectionSyncSelection::AllActive => {
                every::sync_every(self, request, execution, progress)
            }
        }
    }
}

impl Engine {
    #[doc = "The connections `selection` would sync from a provider, in canonical order: active, configured"]
    #[doc = "and not import-only. Reads the book only; no credential is read and no provider is contacted."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the selection's error, such as a missing, inactive or unconfigured connection."]
    pub fn syncable_connections(
        &self,
        selection: ConnectionSyncSelection,
    ) -> Result<Vec<crate::connections::ConnectionDescriptor>, ConnectionSyncError> {
        let mut selected = prepare::select(self, selection)?;
        selected.retain(prepare::has_provider_sync);
        Ok(selected)
    }
}

#[doc = "Prepares, rechecks and runs the request's selected sources in one pass."]
fn sync_one(
    engine: &mut Engine,
    request: &ConnectionSyncRequest,
    execution: &mut SyncExecution<'_>,
    mut progress: Option<&mut dyn ProgressObserver>,
) -> Result<ConnectionSyncSummary, ConnectionSyncError> {
    let mut prepared = prepare::prepare(engine, request)?;
    check_proxy(&prepared, request.tor_proxy.as_ref())?;
    prepare::recheck(engine, &prepared)?;
    let (remote, local): (Vec<_>, Vec<_>) = std::mem::take(&mut prepared.materials)
        .into_iter()
        .partition(|record| record.lnc_pairing.is_some() || record.client_secret.is_some());
    if !local.is_empty() {
        engine
            .store
            .replace_connection_materials(&local)
            .or(Err(ConnectionSyncError::Storage))?;
    }
    let (mut summary, peers) = run::run(engine, prepared, request, execution, &mut progress);
    remember_authorized(engine, remote, &peers, &mut summary);
    let total = u64::try_from(summary.selected).unwrap_or(u64::MAX);
    notify(
        &mut progress,
        OperationProgress::new(ProgressStage::Completed).with_counts(total, Some(total)),
    );
    Ok(summary)
}

fn settings_endpoints(
    settings: Option<&clams_storage_sqlite::api::catalogue::ConnectionSettings>,
) -> Vec<&str> {
    use clams_storage_sqlite::api::catalogue::ConnectionSettings;
    match settings {
        Some(ConnectionSettings::CoreLn(settings)) => vec![settings.endpoint.as_str()],
        Some(ConnectionSettings::Lnd(settings)) => vec![settings.endpoint.as_str()],
        Some(ConnectionSettings::Phoenixd(settings)) => vec![settings.endpoint.as_str()],
        Some(ConnectionSettings::Nwc(settings)) => settings
            .relays
            .iter()
            .map(clams_source::nwc::RelayEndpoint::as_str)
            .collect(),
        Some(ConnectionSettings::Plugin(settings)) => {
            settings.endpoint.as_deref().into_iter().collect()
        }
        _ => Vec::new(),
    }
}

fn check_proxy(
    prepared: &prepare::Prepared,
    proxy: Option<&clams_source::proxy::TorProxy>,
) -> Result<(), ConnectionSyncError> {
    for source in &prepared.sources {
        let settings = source
            .descriptor
            .configuration
            .as_ref()
            .and_then(|record| record.configuration.settings.as_ref());
        let endpoints = settings_endpoints(settings);
        let archive = match &source.family {
            prepare::PreparedFamily::Archive(archive) => {
                Some(archive.archive.source.settings.target())
            }
            prepare::PreparedFamily::Liquid(liquid) => Some(liquid.source.settings.target()),
            prepare::PreparedFamily::ImportRequired
            | prepare::PreparedFamily::Unconfigured
            | prepare::PreparedFamily::Lightning(_)
            | prepare::PreparedFamily::Plugin(_) => None,
        };
        let native = match &source.native {
            native::PreparedNative::Provider(provider) => Some(provider.source.settings.target()),
            native::PreparedNative::NotApplicable => None,
        };
        if proxy.is_none()
            && endpoints
                .into_iter()
                .chain(archive)
                .chain(native)
                .any(onion)
        {
            return Err(ConnectionSyncError::ProviderFailure(Some(
                SyncProviderReason::TorProxyRequired,
            )));
        }
    }
    Ok(())
}

fn onion(endpoint: &str) -> bool {
    let authority = endpoint
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest);
    let authority = authority.split('/').next().unwrap_or(authority);
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    clams_source::proxy::is_onion(authority.split(':').next().unwrap_or(authority))
}

fn remember_authorized(
    engine: &mut Engine,
    records: Vec<clams_storage_sqlite::ConnectionMaterial>,
    peers: &std::collections::BTreeMap<clams_ledger::ConnectionId, bitcoin::secp256k1::PublicKey>,
    summary: &mut ConnectionSyncSummary,
) {
    let mut accepted: Vec<_> = records
        .into_iter()
        .filter(|record| {
            summary.rows.iter().any(|row| {
                row.connection_id == record.binding.connection_id
                    && row.status == ConnectionSyncStatus::Completed
                    && row.error_code.is_none()
            })
        })
        .collect();
    if accepted.is_empty() {
        return;
    }
    let saved = retain_pairing_peers(&mut accepted, peers).and_then(|()| {
        engine
            .store
            .replace_connection_materials(&accepted)
            .or(Err(ConnectionSyncError::Storage))
    });
    if let Err(error) = saved {
        tracing::warn!(error = %error, "remembering validated connection credentials failed");
        for row in &mut summary.rows {
            if accepted
                .iter()
                .any(|record| record.binding.connection_id == row.connection_id)
            {
                row.status = ConnectionSyncStatus::Failed;
                row.error_code = Some(error);
            }
        }
        summary.disposition = ConnectionSyncDisposition::Failed;
    }
}

fn retain_pairing_peers(
    records: &mut [clams_storage_sqlite::ConnectionMaterial],
    peers: &std::collections::BTreeMap<clams_ledger::ConnectionId, bitcoin::secp256k1::PublicKey>,
) -> Result<(), ConnectionSyncError> {
    for record in records {
        if let Some(pairing) = record.lnc_pairing.as_deref() {
            let peer = peers
                .get(&record.binding.connection_id)
                .ok_or(ConnectionSyncError::Internal)?;
            record.lnc_pairing = Some(
                crate::connections::runtime_material::retain_lnc_pairing_peer(pairing, *peer)
                    .or(Err(ConnectionSyncError::InvalidMaterial))?,
            );
        }
    }
    Ok(())
}

