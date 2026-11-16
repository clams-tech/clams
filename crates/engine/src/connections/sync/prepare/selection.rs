#![doc = "Selects the sources a sync invocation will drive from the requested connections."]

use super::super::failure::map_preflight_error;
use super::super::material::{MaterialOccurrence, RuntimeMaterialRole};
use super::super::model::{ConnectionSyncError, ConnectionSyncSelection, SyncRequestReason};
use crate::{EngineRead, connections::ConnectionDescriptor};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, OnchainSourceSettings};
use clams_storage_sqlite::api::{ConnectionCursor, ConnectionKind, ConnectionState, PageLimit};
use std::collections::BTreeSet;

mod material;
pub(super) use material::{ca_role, validate_material_reference};

pub(super) fn select(
    read: &EngineRead<'_>,
    selection: ConnectionSyncSelection,
) -> Result<Vec<ConnectionDescriptor>, ConnectionSyncError> {
    let mut selected = requested_descriptors(read, selection)?;
    selected.sort_by_key(|descriptor| descriptor.connection.id);
    Ok(selected)
}

fn requested_descriptors(
    read: &EngineRead<'_>,
    selection: ConnectionSyncSelection,
) -> Result<Vec<ConnectionDescriptor>, ConnectionSyncError> {
    Ok(match selection {
        ConnectionSyncSelection::One(connection_id) => {
            let descriptor = read
                .connection_descriptor(connection_id)
                .or(Err(ConnectionSyncError::Storage))?
                .ok_or(ConnectionSyncError::InvalidRequest(
                    SyncRequestReason::ConnectionNotFound,
                ))?;
            if descriptor.connection.state != ConnectionState::Active {
                return Err(ConnectionSyncError::InvalidRequest(
                    SyncRequestReason::ConnectionInactive,
                ));
            }
            let kind = descriptor.connection.kind;
            if kind.has_configure_command()
                && descriptor
                    .configuration
                    .as_ref()
                    .and_then(|record| record.configuration.settings.as_ref())
                    .is_none()
            {
                return Err(ConnectionSyncError::InvalidRequest(
                    SyncRequestReason::ConnectionNotConfigured { kind },
                ));
            }
            vec![descriptor]
        }
        ConnectionSyncSelection::AllActive => active_descriptors(read)?,
    })
}

pub(super) fn active_descriptors(
    read: &EngineRead<'_>,
) -> Result<Vec<ConnectionDescriptor>, ConnectionSyncError> {
    let mut selected = Vec::new();
    let mut cursor: Option<ConnectionCursor> = None;
    loop {
        let page = read
            .connection_descriptors(cursor.as_ref(), PageLimit::default())
            .or(Err(ConnectionSyncError::Storage))?;
        selected.extend(
            page.items
                .into_iter()
                .filter(|descriptor| descriptor.connection.state == ConnectionState::Active),
        );
        if page.next.is_none() {
            break;
        }
        cursor = page.next;
    }
    selected.sort_by_key(|descriptor| descriptor.connection.id);
    Ok(selected)
}

pub(super) fn configured_source_id(
    settings: Option<&ConnectionSettings>,
) -> Result<Option<clams_ledger::OnchainSourceId>, ConnectionSyncError> {
    match settings {
        Some(ConnectionSettings::BitcoinAddress(settings)) => Ok(Some(settings.source_id)),
        Some(ConnectionSettings::BitcoinXpub(settings)) => {
            parse_source_id(settings.provider.source_id.as_deref())
        }
        Some(ConnectionSettings::BitcoinDescriptor(settings)) => {
            parse_source_id(settings.provider.source_id.as_deref())
        }
        Some(
            ConnectionSettings::Nwc(_)
            | ConnectionSettings::CoreLn(_)
            | ConnectionSettings::Lnd(_)
            | ConnectionSettings::Phoenixd(_)
            | ConnectionSettings::LiquidDescriptor(_)
            | ConnectionSettings::Plugin,
        )
        | None => Ok(None),
    }
}

fn parse_source_id(
    value: Option<&str>,
) -> Result<Option<clams_ledger::OnchainSourceId>, ConnectionSyncError> {
    let Some(value) = value else {
        return Ok(None);
    };
    value
        .parse::<clams_ledger::OnchainSourceId>()
        .map(Some)
        .map_err(|error| map_preflight_error(&error))
}

pub(super) fn add_cookie_occurrence(
    connection_id: ConnectionId,
    source: &crate::connections::onchain_source::ResolvedOnchainSource,
    roles: &mut BTreeSet<(ConnectionId, RuntimeMaterialRole)>,
    occurrences: &mut Vec<MaterialOccurrence>,
) {
    if let OnchainSourceSettings::BitcoinRpc(settings) = &source.settings
        && roles.insert((connection_id, RuntimeMaterialRole::RpcCookie))
    {
        occurrences.push(MaterialOccurrence {
            connection_id,
            role: RuntimeMaterialRole::RpcCookie,
            path: settings.cookie_path.clone().into(),
        });
    }
}

pub(super) const fn is_import_only(kind: ConnectionKind) -> bool {
    matches!(
        kind,
        ConnectionKind::Custom | ConnectionKind::Phoenix | ConnectionKind::River
    )
}
