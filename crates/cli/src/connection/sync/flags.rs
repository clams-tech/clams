#![doc = r" Checks connection sync flags against the selected connection's stored kind and binds its credential files."]

use std::{error::Error, path::PathBuf};

use clams_engine::connections::{ConnectionSyncMaterialReference, SyncMaterialFile};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;

use crate::{args::connection::sync::SyncArgs, connection::not_accepted};

const fn flag_name(file: SyncMaterialFile) -> &'static str {
    match file {
        SyncMaterialFile::Rune => "--rune-file",
        SyncMaterialFile::Macaroon => "--macaroon-file",
        SyncMaterialFile::LncPairing => "--lnc-pairing-file",
        SyncMaterialFile::Password => "--password-file",
        SyncMaterialFile::Ca => "--ca-file",
    }
}

const fn supplied(args: &SyncArgs, file: SyncMaterialFile) -> Option<&PathBuf> {
    match file {
        SyncMaterialFile::Rune => args.rune_file.as_ref(),
        SyncMaterialFile::Macaroon => args.macaroon_file.as_ref(),
        SyncMaterialFile::LncPairing => args.lnc_pairing_file.as_ref(),
        SyncMaterialFile::Password => args.password_file.as_ref(),
        SyncMaterialFile::Ca => args.ca_file.as_ref(),
    }
}

#[doc = r" Rejects the first flag the stored `kind` does not accept, naming the kinds that do."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the rejection for an import-only kind, or for a credential file the kind does not"]
#[doc = r" accept."]
pub(super) fn check(args: &SyncArgs, kind: ConnectionKind) -> Result<(), Box<dyn Error>> {
    if !kind.has_configure_command() {
        return Err(import_only(kind));
    }
    for file in SyncMaterialFile::ALL {
        if supplied(args, file).is_some() && !file.kinds().contains(&kind) {
            return Err(not_accepted(flag_name(file), file.kinds(), kind));
        }
    }
    Ok(())
}

#[doc = r" The supplied credential files bound to `connection_id`, or nothing when the sync"]
#[doc = r" reuses saved credentials."]
pub(super) fn material(
    args: &SyncArgs,
    connection_id: ConnectionId,
) -> Option<ConnectionSyncMaterialReference> {
    SyncMaterialFile::ALL
        .into_iter()
        .any(|file| supplied(args, file).is_some())
        .then(|| ConnectionSyncMaterialReference {
            connection_id,
            rune_file: args.rune_file.clone(),
            macaroon_file: args.macaroon_file.clone(),
            lnc_pairing_file: args.lnc_pairing_file.clone(),
            password_file: args.password_file.clone(),
            ca_file: args.ca_file.clone(),
        })
}

#[doc = r" The rejection for syncing an import-only connection."]
pub(super) fn import_only(kind: ConnectionKind) -> Box<dyn Error> {
    format!(
        "{0} connections are import-only and have no provider sync; use connection import {0}",
        kind.as_str()
    )
    .into()
}
