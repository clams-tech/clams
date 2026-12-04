#![doc = "The credential files a connection accepts at add or configure, and their byte bounds."]

use clams_storage_sqlite::api::ConnectionKind;

#[doc = "One credential file a connection can be given, and the kinds that accept it.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialFile {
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

impl CredentialFile {
    #[doc = "Every credential file, in flag order.\n"]
    pub const ALL: [Self; 5] = [
        Self::Rune,
        Self::Macaroon,
        Self::LncPairing,
        Self::Password,
        Self::Ca,
    ];

    #[doc = "A fixed, non-secret name for this file in messages.\n"]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rune => "rune",
            Self::Macaroon => "macaroon",
            Self::LncPairing => "LNC pairing",
            Self::Password => "password",
            Self::Ca => "CA",
        }
    }

    #[doc = "The largest file of this kind a `kind` connection accepts, in bytes.\n"]
    #[must_use]
    pub const fn maximum_bytes(self, kind: ConnectionKind) -> usize {
        match (self, kind) {
            (Self::Rune, _) => crate::connections::runtime_material::MAX_CORE_LN_RUNE_FILE_BYTES,
            (Self::Macaroon, _) => clams_lnd::MAX_LND_MACAROON_BYTES,
            (Self::LncPairing, _) => {
                crate::connections::runtime_material::MAX_LNC_PAIRING_FILE_BYTES
            }
            (Self::Password, _) => {
                crate::connections::runtime_material::MAX_PHOENIXD_PASSWORD_FILE_BYTES
            }
            (Self::Ca, ConnectionKind::CoreLn) => clams_cln::MAX_CLN_TLS_PEM_BYTES,
            (Self::Ca, ConnectionKind::Nwc) => clams_nwc::relay::MAX_ADDITIONAL_ROOT_PEM_BYTES,
            (Self::Ca, ConnectionKind::Phoenixd) => clams_phoenixd::MAX_TLS_PEM_BYTES,
            (Self::Ca, _) => clams_lnd::MAX_LND_TLS_PEM_BYTES,
        }
    }

    #[doc = "The connection kinds that accept this file.\n"]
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
                ConnectionKind::Plugin,
            ],
        }
    }
}
