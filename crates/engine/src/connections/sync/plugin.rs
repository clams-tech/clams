#![doc = "Plugin adapter of generic connection sync: loads the connection's plugin once per invocation, re-maps, then pages."]

use std::sync::Arc;
use std::time::Instant;

use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use clams_plugin_host::{CallControl, PluginError};
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, PluginConnectionConfiguration};

use super::lightning::base_outcome;
use super::model::{
    ConnectionSyncAction, ConnectionSyncError, ConnectionSyncFamilyDetail, ConnectionSyncRequest,
    ConnectionSyncStatus, PluginSyncFailure,
};
use super::prepare::SourceDrive;
use super::run::FamilyDriveOutcome;
use crate::Engine;
use crate::connections::plugin::{PluginSession, PluginSyncError, admit};
use crate::connections::{ConnectionDescriptor, PluginSyncStats, SyncExecution, SyncStop};
use crate::plugins::PluginStoreError;

#[doc = "A plugin connection ready to sync: its label, its plugin, its stored credential, `None` until it"]
#[doc = "is authorized, and the requested mode."]
pub(super) struct PreparedPlugin {
    label: String,
    plugin: PluginId,
    settings: PluginConnectionConfiguration,
    secret: Option<Vec<u8>>,
    ca: Option<Vec<u8>>,
    full: bool,
}

pub(super) fn prepare(
    engine: &Engine,
    descriptor: &ConnectionDescriptor,
    request: &ConnectionSyncRequest,
) -> Result<PreparedPlugin, ConnectionSyncError> {
    let connection_id = descriptor.connection.id;
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    let plugin = read
        .view()
        .connection_plugin(connection_id)
        .or(Err(ConnectionSyncError::Storage))?
        .ok_or(ConnectionSyncError::InvalidConfiguration)?;
    let (secret, ca) = read
        .view()
        .connection_material(connection_id)
        .or(Err(ConnectionSyncError::Storage))?
        .map_or((None, None), |material| {
            (material.plugin_secret, material.ca)
        });
    let configuration = &descriptor
        .configuration
        .as_ref()
        .ok_or(ConnectionSyncError::InvalidConfiguration)?
        .configuration;
    let Some(ConnectionSettings::Plugin(settings)) = &configuration.settings else {
        return Err(ConnectionSyncError::InvalidConfiguration);
    };
    Ok(PreparedPlugin {
        label: configuration.label.clone(),
        plugin,
        settings: settings.clone(),
        secret,
        ca,
        full: request.action == ConnectionSyncAction::Full,
    })
}

pub(super) fn recheck(
    engine: &Engine,
    connection_id: ConnectionId,
    prepared: &PreparedPlugin,
) -> Result<(), ConnectionSyncError> {
    let read = engine.read().or(Err(ConnectionSyncError::Storage))?;
    let current = read
        .view()
        .connection_plugin(connection_id)
        .or(Err(ConnectionSyncError::Storage))?;
    if current.as_ref() == Some(&prepared.plugin) {
        Ok(())
    } else {
        Err(ConnectionSyncError::StaleSource)
    }
}

const fn plugin_failure(error: &PluginError) -> PluginSyncFailure {
    match error {
        PluginError::Load { .. }
        | PluginError::ForbiddenImports { .. }
        | PluginError::Kind { .. }
        | PluginError::Interface { .. } => PluginSyncFailure::Unloadable,
        PluginError::OriginRefused { .. }
        | PluginError::Cancelled { .. }
        | PluginError::WallTime { .. }
        | PluginError::Memory { .. }
        | PluginError::Trap { .. } => PluginSyncFailure::Sandbox,
        PluginError::ReauthorizationRequired { .. } => PluginSyncFailure::ReauthorizationRequired,
        PluginError::LicenseInvalid { .. } => PluginSyncFailure::LicenseRequired,
        PluginError::RateLimited { .. } => PluginSyncFailure::RateLimited,
        PluginError::Transient { .. } => PluginSyncFailure::Transient,
        PluginError::Failed { .. } => PluginSyncFailure::Failed,
        PluginError::InvalidOutput { .. } => PluginSyncFailure::InvalidOutput,
    }
}

const fn sync_code(error: &PluginSyncError) -> ConnectionSyncError {
    match error {
        PluginSyncError::Plugin(error) => ConnectionSyncError::PluginFailure(plugin_failure(error)),
        PluginSyncError::ResyncLoop { .. } => {
            ConnectionSyncError::PluginFailure(PluginSyncFailure::ResyncLoop)
        }
        PluginSyncError::Storage(_) => ConnectionSyncError::Storage,
        PluginSyncError::Clock => ConnectionSyncError::Internal,
    }
}

const fn load_failure(error: &PluginStoreError) -> PluginSyncFailure {
    match error {
        PluginStoreError::NotInstalled { .. } => PluginSyncFailure::NotInstalled,
        PluginStoreError::LicenseRequired { .. } | PluginStoreError::License { .. } => {
            PluginSyncFailure::LicenseRequired
        }
        PluginStoreError::Plugin(error) => plugin_failure(error),
        PluginStoreError::NotConnector { .. }
        | PluginStoreError::NotReport { .. }
        | PluginStoreError::Io { .. }
        | PluginStoreError::TooLarge { .. }
        | PluginStoreError::ManifestText { .. }
        | PluginStoreError::Manifest { .. }
        | PluginStoreError::Mismatch { .. }
        | PluginStoreError::Source { .. }
        | PluginStoreError::Download { .. }
        | PluginStoreError::DownloadStatus { .. }
        | PluginStoreError::PublisherKey { .. }
        | PluginStoreError::Signature { .. }
        | PluginStoreError::ComponentDigest { .. }
        | PluginStoreError::PublisherRequired { .. }
        | PluginStoreError::PublisherChanged { .. }
        | PluginStoreError::PayloadMismatch { .. }
        | PluginStoreError::CsvMapping { .. }
        | PluginStoreError::Limits(_) => PluginSyncFailure::Unloadable,
    }
}

struct Ending {
    status: ConnectionSyncStatus,
    stop: Option<SyncStop>,
    error: Option<ConnectionSyncError>,
    failure: Option<String>,
}

impl Ending {
    const fn failed(error: ConnectionSyncError, failure: String) -> Self {
        Self {
            status: ConnectionSyncStatus::Failed,
            stop: None,
            error: Some(error),
            failure: Some(failure),
        }
    }

    #[doc = "A failure whose error chain is logged before it is reduced to its sync code and message."]
    fn failed_with(code: ConnectionSyncError, error: &(dyn std::error::Error + 'static)) -> Self {
        crate::logging::sync_failure(code.code(), error);
        Self::failed(code, error.to_string())
    }

    const fn stopped(stop: Option<SyncStop>) -> Self {
        Self {
            status: match stop {
                Some(_) => ConnectionSyncStatus::Limited,
                None => ConnectionSyncStatus::Completed,
            },
            stop,
            error: None,
            failure: None,
        }
    }
}

fn run(
    engine: &mut Engine,
    connection_id: ConnectionId,
    prepared: PreparedPlugin,
    execution: &mut SyncExecution<'_>,
    stats: &mut PluginSyncStats,
) -> Ending {
    let observer = SyncExecution::new(execution.deadline(), execution.cancellation_token());
    let stop = || observer.time_stop(Instant::now());
    if let Some(reason) = stop() {
        return Ending::stopped(Some(reason));
    }
    let Some(secret) = prepared.secret else {
        return Ending::failed(
            ConnectionSyncError::AuthorizationRequired,
            format!(
                "\"{}\" is not authorized; run `clams-cli connection authorize --connection {connection_id}`",
                prepared.label
            ),
        );
    };
    let Some(plugins) = execution.plugins_mut() else {
        let error = PluginStoreError::NotInstalled {
            plugin: prepared.plugin,
        };
        return Ending::failed(
            ConnectionSyncError::PluginFailure(PluginSyncFailure::NotInstalled),
            error.to_string(),
        );
    };
    let licensed = match plugins.licensed(&prepared.plugin) {
        Ok(licensed) => licensed,
        Err(error) => {
            return Ending::failed_with(
                ConnectionSyncError::PluginFailure(load_failure(&error)),
                &error,
            );
        }
    };
    let (loaded, license) = licensed;
    let input = match admit(loaded, &prepared.settings, prepared.ca.as_deref()) {
        Ok(input) => input,
        Err(error) => {
            crate::logging::sync_failure(
                ConnectionSyncError::InvalidConfiguration.code(),
                crate::logging::as_error(&error),
            );
            return Ending::failed(
                ConnectionSyncError::InvalidConfiguration,
                format!(
                    "{error}; update the settings with `clams-cli connection configure --connection {connection_id}`"
                ),
            );
        }
    };
    tracing::debug!(plugin = %prepared.plugin, full = prepared.full, "plugin session opening");
    let mut session =
        match PluginSession::open(engine, connection_id, (loaded, license), secret, input) {
            Ok(session) => session,
            Err(error) => return Ending::failed_with(sync_code(&error), &error),
        };
    let token = observer.cancellation_token().clone();
    let control = CallControl::new(
        Some(observer.deadline()),
        Some(Arc::new(move || token.is_cancelled())),
    );
    let synced = session
        .remap(engine, &stop, &control)
        .and_then(|(remapped, stopped)| {
            stats.remapped = remapped;
            if let Some(reason) = stopped {
                Ok(Some(reason))
            } else {
                session.sync(engine, prepared.full, &stop, &control, stats)
            }
        });
    match synced {
        Ok(stop) => Ending::stopped(stop),
        Err(error) => Ending::failed_with(sync_code(&error), &error),
    }
}

#[doc = "Syncs one plugin connection through the invocation's installed plugins, loading its plugin only"]
#[doc = "when no earlier connection of the invocation already did."]
pub(super) fn drive(
    engine: &mut Engine,
    prepared: PreparedPlugin,
    source: &mut SourceDrive<'_, '_>,
) -> FamilyDriveOutcome {
    let connection_id = source.connection_id();
    let plugin = prepared.plugin.clone();
    let mut stats = PluginSyncStats::default();
    let ending = run(
        engine,
        connection_id,
        prepared,
        source.execution(),
        &mut stats,
    );
    base_outcome(
        ending.status,
        ConnectionSyncFamilyDetail::Plugin {
            plugin,
            stats,
            failure: ending.failure,
        },
        ending.stop,
        ending.error,
    )
}
