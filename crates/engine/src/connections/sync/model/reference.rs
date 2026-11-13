#![doc = "Runtime-material references for one connection sync."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use std::path::PathBuf;

#[doc = "Runtime-material paths for one connection.\n"]
#[derive(Clone)]
pub struct ConnectionSyncMaterialReference {
    #[doc = "Connection identity that owns the referenced material.\n"]
    pub connection_id: ConnectionId,
    #[doc = "Optional Core Lightning rune file.\n"]
    pub rune_file: Option<PathBuf>,
    #[doc = "Optional LND macaroon file.\n"]
    pub macaroon_file: Option<PathBuf>,
    #[doc = "Optional LNC pairing file.\n"]
    pub lnc_pairing_file: Option<PathBuf>,
    #[doc = "Optional Phoenixd password file.\n"]
    pub password_file: Option<PathBuf>,
    #[doc = "Optional provider certificate-authority file used to validate its server certificate.\n"]
    pub ca_file: Option<PathBuf>,
}

#[doc = "One credential file a connection sync can be given, and the kinds that accept it.\n"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyncMaterialFile {
    #[doc = "Core Lightning rune.\n"]
    Rune,
    #[doc = "LND macaroon.\n"]
    Macaroon,
    #[doc = "LND Lightning Node Connect pairing.\n"]
    LncPairing,
    #[doc = "Phoenixd password.\n"]
    Password,
    #[doc = "Provider certificate authority.\n"]
    Ca,
}

impl SyncMaterialFile {
    #[doc = "Every credential file in reference field order.\n"]
    pub const ALL: [Self; 5] = [
        Self::Rune,
        Self::Macaroon,
        Self::LncPairing,
        Self::Password,
        Self::Ca,
    ];

    #[doc = "The connection kinds whose sync accepts this file.\n"]
    #[must_use]
    pub const fn kinds(self) -> &'static [ConnectionKind] {
        match self {
            Self::Rune => &[ConnectionKind::CoreLn],
            Self::Macaroon | Self::LncPairing => &[ConnectionKind::Lnd],
            Self::Password => &[ConnectionKind::Phoenixd],
            Self::Ca => &[
                ConnectionKind::CoreLn,
                ConnectionKind::Lnd,
                ConnectionKind::Nwc,
                ConnectionKind::Phoenixd,
            ],
        }
    }

    #[doc = "The path this reference supplies for this file, when present.\n"]
    #[must_use]
    pub const fn path(self, reference: &ConnectionSyncMaterialReference) -> Option<&PathBuf> {
        match self {
            Self::Rune => reference.rune_file.as_ref(),
            Self::Macaroon => reference.macaroon_file.as_ref(),
            Self::LncPairing => reference.lnc_pairing_file.as_ref(),
            Self::Password => reference.password_file.as_ref(),
            Self::Ca => reference.ca_file.as_ref(),
        }
    }
}
