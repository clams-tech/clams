#![doc = r" Put of connection configurations and registration of their source authorities."]

use crate::api::StorageError;
use crate::api::catalogue::{
    ConnectionConfiguration, ConnectionConfigurationRecord, ConnectionSettings, WatchedSources,
};
use rusqlite::Transaction;

use crate::catalogue::{
    active_connection_identity, configuration, next_revision, write_configuration,
};

pub(super) fn put(
    tx: &Transaction<'_>,
    definition: &ConnectionConfiguration,
    watched: Option<&WatchedSources>,
) -> Result<(), StorageError> {
    let kind = active_connection_identity(tx, definition.connection_id)?.0;
    definition.validate_for_kind(kind)?;
    let old = configuration(tx, definition.connection_id)?;
    register_source_authorities(tx, definition, watched)?;
    let endpoint_only = old
        .as_ref()
        .is_some_and(|old| only_endpoint_differs(&old.configuration, definition));
    let revision = match (&old, watched) {
        (Some(old), None)
            if only_label_differs(&old.configuration, definition) || endpoint_only =>
        {
            old.revision
        }
        _ => next_revision(old.as_ref().map(|value| value.revision).unwrap_or_default())?,
    };
    write_configuration(
        tx,
        &ConnectionConfigurationRecord {
            configuration: definition.clone(),
            revision,
        },
    )?;
    let changed_rpc_source = old
        .as_ref()
        .is_some_and(|old| only_lnd_source_differs(&old.configuration, definition));
    let preserve_material = old
        .as_ref()
        .is_some_and(|old| credentials_stay_compatible(&old.configuration, definition));
    crate::connection_material::configuration_changed(
        tx,
        definition.connection_id,
        revision,
        preserve_material,
    )?;
    if changed_rpc_source {
        crate::connection_material::clear_connection_rpc(tx, definition.connection_id)?;
    }
    Ok(())
}

fn only_endpoint_differs(old: &ConnectionConfiguration, new: &ConnectionConfiguration) -> bool {
    if old.source_override != new.source_override {
        return false;
    }
    match (&old.settings, &new.settings) {
        (Some(ConnectionSettings::CoreLn(prev)), Some(ConnectionSettings::CoreLn(curr))) => {
            let mut normalized = prev.clone();
            normalized.endpoint.clone_from(&curr.endpoint);
            prev.endpoint != curr.endpoint && normalized == *curr
        }
        (Some(ConnectionSettings::Lnd(prev)), Some(ConnectionSettings::Lnd(curr))) => {
            let mut normalized = prev.clone();
            normalized.endpoint.clone_from(&curr.endpoint);
            prev.endpoint != curr.endpoint && normalized == *curr
        }
        (Some(ConnectionSettings::Phoenixd(prev)), Some(ConnectionSettings::Phoenixd(curr))) => {
            let mut normalized = prev.clone();
            normalized.endpoint.clone_from(&curr.endpoint);
            prev.endpoint != curr.endpoint && normalized == *curr
        }
        _ => false,
    }
}

fn credentials_stay_compatible(
    old: &ConnectionConfiguration,
    new: &ConnectionConfiguration,
) -> bool {
    if old.settings == new.settings && old.source_override == new.source_override {
        return true;
    }
    if only_lnd_source_differs(old, new) || only_liquid_policy_asset_differs(old, new) {
        return true;
    }
    if old.source_override != new.source_override {
        return false;
    }
    settings_keep_credentials(old.settings.as_ref(), new.settings.as_ref())
}

fn settings_keep_credentials(
    old: Option<&ConnectionSettings>,
    new: Option<&ConnectionSettings>,
) -> bool {
    match (old, new) {
        (Some(ConnectionSettings::CoreLn(prev)), Some(ConnectionSettings::CoreLn(curr))) => {
            prev.transport == curr.transport
                && prev.node_id == curr.node_id
                && prev.network == curr.network
        }
        (Some(ConnectionSettings::Lnd(prev)), Some(ConnectionSettings::Lnd(curr))) => {
            use crate::api::catalogue::LndTransport;
            matches!(prev.transport, LndTransport::Lnc)
                == matches!(curr.transport, LndTransport::Lnc)
                && prev.node_id == curr.node_id
                && prev.network == curr.network
        }
        (Some(ConnectionSettings::Phoenixd(prev)), Some(ConnectionSettings::Phoenixd(curr))) => {
            prev.node_id == curr.node_id && prev.network == curr.network
        }
        (
            Some(ConnectionSettings::LiquidDescriptor(prev)),
            Some(ConnectionSettings::LiquidDescriptor(curr)),
        ) => prev.members == curr.members,
        (Some(ConnectionSettings::Plugin(_)), Some(ConnectionSettings::Plugin(_))) => true,
        _ => false,
    }
}

fn only_lnd_source_differs(old: &ConnectionConfiguration, new: &ConnectionConfiguration) -> bool {
    if old.source_override != new.source_override {
        return false;
    }
    let (Some(ConnectionSettings::Lnd(previous)), Some(ConnectionSettings::Lnd(current))) =
        (&old.settings, &new.settings)
    else {
        return false;
    };
    if previous.onchain_source_id == current.onchain_source_id {
        return false;
    }
    let mut normalized = previous.clone();
    normalized.onchain_source_id = current.onchain_source_id;
    normalized == *current
}

fn only_liquid_policy_asset_differs(
    old: &ConnectionConfiguration,
    new: &ConnectionConfiguration,
) -> bool {
    if old.source_override != new.source_override {
        return false;
    }
    let (
        Some(ConnectionSettings::LiquidDescriptor(previous)),
        Some(ConnectionSettings::LiquidDescriptor(current)),
    ) = (&old.settings, &new.settings)
    else {
        return false;
    };
    if previous.policy_asset == current.policy_asset {
        return false;
    }
    let mut normalized = previous.clone();
    normalized.policy_asset = current.policy_asset;
    normalized == *current
}

#[doc = "A new label alone changes nothing a journal build reads, so it keeps the configuration revision and the"]
#[doc = "connection's journals stay current."]
fn only_label_differs(old: &ConnectionConfiguration, new: &ConnectionConfiguration) -> bool {
    old.label != new.label
        && *old
            == ConnectionConfiguration {
                label: old.label.clone(),
                ..new.clone()
            }
}

fn register_source_authorities(
    tx: &Transaction<'_>,
    definition: &ConnectionConfiguration,
    watched: Option<&WatchedSources>,
) -> Result<(), StorageError> {
    crate::catalogue::claim_node_sources(tx, definition)?;
    crate::catalogue::replace_watched(tx, definition.connection_id, watched)
}
