#![doc = "Validates runtime material references and their files for selected connections."]

use super::super::super::material::{MaterialOccurrence, RuntimeMaterialRole};
use super::super::super::model::ConnectionSyncError;
use super::is_import_only;
use crate::connections::{ConnectionDescriptor, SyncMaterialFile};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, LndTransport};
use std::path::PathBuf;

pub(in super::super) fn validate_material_reference(
    descriptor: &ConnectionDescriptor,
    reference: Option<&crate::connections::ConnectionSyncMaterialReference>,
) -> Result<Vec<MaterialOccurrence>, ConnectionSyncError> {
    let kind = descriptor.connection.kind;
    let connection_id = descriptor.connection.id;
    let Some(reference) = reference else {
        return Ok(Vec::new());
    };
    if is_import_only(kind) {
        return if no_materials(reference) {
            Ok(Vec::new())
        } else {
            Err(ConnectionSyncError::InvalidMaterial)
        };
    }
    let mut occurrences = Vec::new();
    let valid = match kind {
        ConnectionKind::CoreLn => provider_materials(
            reference,
            connection_id,
            &mut occurrences,
            kind,
            &[
                (SyncMaterialFile::Rune, RuntimeMaterialRole::CoreLnRune),
                (SyncMaterialFile::Ca, RuntimeMaterialRole::CoreLnCa),
            ],
        ),
        ConnectionKind::Lnd => {
            let ca_role = ca_role(descriptor).unwrap_or(RuntimeMaterialRole::LndCa);
            provider_materials(
                reference,
                connection_id,
                &mut occurrences,
                kind,
                &[
                    (SyncMaterialFile::Macaroon, RuntimeMaterialRole::LndMacaroon),
                    (
                        SyncMaterialFile::LncPairing,
                        RuntimeMaterialRole::LncPairing,
                    ),
                    (SyncMaterialFile::Ca, ca_role),
                ],
            ) && !(reference.macaroon_file.is_some() && reference.lnc_pairing_file.is_some())
        }
        ConnectionKind::Nwc => provider_materials(
            reference,
            connection_id,
            &mut occurrences,
            kind,
            &[(SyncMaterialFile::Ca, RuntimeMaterialRole::NwcAdditionalRoot)],
        ),
        ConnectionKind::Phoenixd => provider_materials(
            reference,
            connection_id,
            &mut occurrences,
            kind,
            &[
                (
                    SyncMaterialFile::Password,
                    RuntimeMaterialRole::PhoenixdPassword,
                ),
                (SyncMaterialFile::Ca, RuntimeMaterialRole::PhoenixdCa),
            ],
        ),
        ConnectionKind::Address
        | ConnectionKind::XPub
        | ConnectionKind::Descriptor
        | ConnectionKind::LiquidDescriptor
        | ConnectionKind::Phoenix
        | ConnectionKind::Custom
        | ConnectionKind::River
        | ConnectionKind::Plugin => no_materials(reference),
    };
    if valid {
        Ok(occurrences)
    } else {
        Err(ConnectionSyncError::InvalidMaterial)
    }
}

fn provider_materials(
    reference: &crate::connections::ConnectionSyncMaterialReference,
    connection_id: ConnectionId,
    occurrences: &mut Vec<MaterialOccurrence>,
    kind: ConnectionKind,
    allowed: &[(SyncMaterialFile, RuntimeMaterialRole)],
) -> bool {
    for (file, role) in allowed {
        add_material_occurrence(occurrences, connection_id, file.path(reference), *role);
    }
    SyncMaterialFile::ALL
        .iter()
        .filter(|file| !file.kinds().contains(&kind))
        .all(|file| file.path(reference).is_none())
}

fn add_material_occurrence(
    occurrences: &mut Vec<MaterialOccurrence>,
    connection_id: ConnectionId,
    path: Option<&PathBuf>,
    role: RuntimeMaterialRole,
) {
    if let Some(path) = path {
        occurrences.push(MaterialOccurrence {
            connection_id,
            role,
            path: path.clone(),
        });
    }
}

fn no_materials(reference: &crate::connections::ConnectionSyncMaterialReference) -> bool {
    SyncMaterialFile::ALL
        .iter()
        .all(|file| file.path(reference).is_none())
}

pub(in super::super) fn ca_role(descriptor: &ConnectionDescriptor) -> Option<RuntimeMaterialRole> {
    let settings = descriptor
        .configuration
        .as_ref()?
        .configuration
        .settings
        .as_ref()?;
    match settings {
        ConnectionSettings::CoreLn(_) => Some(RuntimeMaterialRole::CoreLnCa),
        ConnectionSettings::Lnd(settings) => Some(if settings.transport == LndTransport::Lnc {
            RuntimeMaterialRole::LncCa
        } else {
            RuntimeMaterialRole::LndCa
        }),
        ConnectionSettings::Nwc(_) => Some(RuntimeMaterialRole::NwcAdditionalRoot),
        ConnectionSettings::Phoenixd(_) => Some(RuntimeMaterialRole::PhoenixdCa),
        ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::LiquidDescriptor(_)
        | ConnectionSettings::Plugin => None,
    }
}
