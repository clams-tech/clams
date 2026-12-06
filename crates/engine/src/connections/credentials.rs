#![doc = "Credential files saved at add or configure: kind acceptance, replacement and local checks."]

use std::fmt;

use clams_storage_sqlite::{
    ConnectionMaterial, ConnectionMaterialBinding,
    api::{
        ConnectionKind,
        catalogue::{ConnectionSettings, LndTransport},
    },
};

mod file;

pub use file::CredentialFile;

use super::{ConnectionSetupError, runtime_material};

#[doc = "Credential file contents supplied to add or configure one connection."]
#[doc = ""]
#[doc = "An authentication file (rune, macaroon, LNC pairing or password) replaces the connection's"]
#[doc = "whole saved set, so an omitted CA is cleared. A CA alone keeps the saved authentication."]
#[non_exhaustive]
#[derive(Clone, Default)]
pub struct ConnectionCredentials {
    #[doc = "Core Lightning rune file."]
    pub rune: Option<Vec<u8>>,
    #[doc = "LND REST or gRPC macaroon file."]
    pub macaroon: Option<Vec<u8>>,
    #[doc = "LND Lightning Node Connect pairing JSON file."]
    pub lnc_pairing: Option<Vec<u8>>,
    #[doc = "Phoenixd limited-access password file."]
    pub password: Option<Vec<u8>>,
    #[doc = "PEM certificate authority for the provider's TLS endpoint."]
    pub ca: Option<Vec<u8>>,
}

impl ConnectionCredentials {
    #[doc = "Creates an empty credential set."]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            rune: None,
            macaroon: None,
            lnc_pairing: None,
            password: None,
            ca: None,
        }
    }

    #[doc = "Supplies the Core Lightning rune file bytes."]
    #[must_use]
    pub fn with_rune(mut self, rune: impl Into<Option<Vec<u8>>>) -> Self {
        self.rune = rune.into();
        self
    }

    #[doc = "Supplies the LND macaroon file bytes."]
    #[must_use]
    pub fn with_macaroon(mut self, macaroon: impl Into<Option<Vec<u8>>>) -> Self {
        self.macaroon = macaroon.into();
        self
    }

    #[doc = "Supplies the LND LNC pairing JSON bytes."]
    #[must_use]
    pub fn with_lnc_pairing(mut self, lnc_pairing: impl Into<Option<Vec<u8>>>) -> Self {
        self.lnc_pairing = lnc_pairing.into();
        self
    }

    #[doc = "Supplies the Phoenixd password file bytes."]
    #[must_use]
    pub fn with_password(mut self, password: impl Into<Option<Vec<u8>>>) -> Self {
        self.password = password.into();
        self
    }

    #[doc = "Supplies the PEM certificate authority bytes."]
    #[must_use]
    pub fn with_ca(mut self, ca: impl Into<Option<Vec<u8>>>) -> Self {
        self.ca = ca.into();
        self
    }

    #[doc = "The contents supplied for `file`, if any."]
    #[must_use]
    pub const fn file(&self, file: CredentialFile) -> Option<&Vec<u8>> {
        match file {
            CredentialFile::Rune => self.rune.as_ref(),
            CredentialFile::Macaroon => self.macaroon.as_ref(),
            CredentialFile::LncPairing => self.lnc_pairing.as_ref(),
            CredentialFile::Password => self.password.as_ref(),
            CredentialFile::Ca => self.ca.as_ref(),
        }
    }

    #[doc = "Whether no credential file was supplied."]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        CredentialFile::ALL
            .iter()
            .all(|file| self.file(*file).is_none())
    }

    const fn authenticates(&self) -> bool {
        self.rune.is_some()
            || self.macaroon.is_some()
            || self.lnc_pairing.is_some()
            || self.password.is_some()
    }
}

impl fmt::Debug for ConnectionCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ConnectionCredentials(<redacted>)")
    }
}

#[doc = "Rejects a supplied file a `kind` connection does not accept."]
pub(super) fn require_accepted(
    credentials: &ConnectionCredentials,
    kind: ConnectionKind,
) -> Result<(), ConnectionSetupError> {
    for file in CredentialFile::ALL {
        if credentials.file(file).is_some() && !file.kinds().contains(&kind) {
            return Err(ConnectionSetupError::CredentialNotAccepted {
                credential: file.name(),
                kind: kind.as_str(),
            });
        }
    }
    Ok(())
}

#[doc = "The material saved for `binding` once `credentials` replace or extend `base`."]
pub(super) fn merge(
    binding: &ConnectionMaterialBinding,
    base: Option<ConnectionMaterial>,
    credentials: &ConnectionCredentials,
) -> ConnectionMaterial {
    let mut material = base.unwrap_or(ConnectionMaterial {
        binding: binding.clone(),
        rune: None,
        macaroon: None,
        lnc_pairing: None,
        client_secret: None,
        password: None,
        ca: None,
        rpc_cookie: None,
        liquid_viewing: None,
        plugin_secret: None,
    });
    material.binding.connection_id = binding.connection_id;
    material.binding.generation = binding.generation;
    material.binding.configuration_revision = binding.configuration_revision;
    if credentials.authenticates() {
        material.rune.clone_from(&credentials.rune);
        material.macaroon.clone_from(&credentials.macaroon);
        material.lnc_pairing.clone_from(&credentials.lnc_pairing);
        material.password.clone_from(&credentials.password);
    }
    material.ca.clone_from(&credentials.ca);
    material
}

#[doc = "Fills in an auto-generated client private key when an LNC pairing omits `local_key`."]
pub(super) fn normalize_lnc_pairing(
    settings: &ConnectionSettings,
    material: &mut ConnectionMaterial,
) -> Result<(), ConnectionSetupError> {
    if let ConnectionSettings::Lnd(lnd) = settings
        && lnd.transport == LndTransport::Lnc
        && let Some(bytes) = material.lnc_pairing.as_deref()
    {
        let normalized = runtime_material::normalize_lnc_pairing_file(bytes)
            .map_err(invalid(CredentialFile::LncPairing))?;
        material.lnc_pairing = Some(normalized);
    }
    Ok(())
}

#[doc = "Checks saved `material` against `settings` locally, the same checks sync makes before it"]
#[doc = "contacts the provider."]
pub(super) fn check(
    settings: &ConnectionSettings,
    material: &ConnectionMaterial,
) -> Result<(), ConnectionSetupError> {
    let ca = material.ca.as_deref();
    match settings {
        ConnectionSettings::CoreLn(settings) => {
            let rune = required(
                material.rune.as_deref(),
                CredentialFile::Rune,
                ConnectionKind::CoreLn.as_str(),
            )?;
            let rune = runtime_material::decode_core_ln_rune(rune)
                .map_err(invalid(CredentialFile::Rune))?
                .into_string();
            super::core_ln::check_credentials(settings, &rune, ca)?;
        }
        ConnectionSettings::Lnd(settings) => check_lnd(settings, material)?,
        ConnectionSettings::Phoenixd(settings) => {
            let password = required(
                material.password.as_deref(),
                CredentialFile::Password,
                ConnectionKind::Phoenixd.as_str(),
            )?;
            let password = runtime_material::decode_phoenixd_password(password)
                .map_err(invalid(CredentialFile::Password))?
                .into_string();
            super::phoenixd::check_credentials(settings, &password, ca)?;
        }
        ConnectionSettings::Nwc(settings) => {
            let secret = material
                .client_secret
                .as_deref()
                .ok_or(ConnectionSetupError::PairingRequired)?;
            let secret = String::from_utf8_lossy(secret);
            super::nwc::check_credentials(settings, &secret, ca)?;
        }
        ConnectionSettings::LiquidDescriptor(_)
        | ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::Plugin(_)
        | ConnectionSettings::Custom(_)
        | _ => {}
    }
    Ok(())
}

fn check_lnd(
    settings: &clams_storage_sqlite::api::catalogue::LndConnectionConfiguration,
    material: &ConnectionMaterial,
) -> Result<(), ConnectionSetupError> {
    let ca = material.ca.as_deref();
    let kind = ConnectionKind::Lnd.as_str();
    if settings.transport == LndTransport::Lnc {
        if material.macaroon.is_some() {
            return Err(ConnectionSetupError::WrongLndCredential {
                transport: "LNC",
                expected: CredentialFile::LncPairing.name(),
            });
        }
        let pairing = required(
            material.lnc_pairing.as_deref(),
            CredentialFile::LncPairing,
            kind,
        )?;
        let pairing = runtime_material::decode_lnc_pairing_file(pairing)
            .map_err(invalid(CredentialFile::LncPairing))?;
        super::lnd::check_lnc_pairing(settings, pairing, ca)?;
        return Ok(());
    }
    if material.lnc_pairing.is_some() {
        return Err(ConnectionSetupError::WrongLndCredential {
            transport: "REST or gRPC",
            expected: CredentialFile::Macaroon.name(),
        });
    }
    let macaroon = required(material.macaroon.as_deref(), CredentialFile::Macaroon, kind)?;
    super::lnd::check_macaroon(settings, macaroon, ca)?;
    Ok(())
}

fn required<'a>(
    bytes: Option<&'a [u8]>,
    file: CredentialFile,
    kind: &'static str,
) -> Result<&'a [u8], ConnectionSetupError> {
    bytes.ok_or(ConnectionSetupError::CredentialRequired {
        credential: file.name(),
        kind,
    })
}

fn invalid(
    file: CredentialFile,
) -> impl FnOnce(runtime_material::RuntimeMaterialError) -> ConnectionSetupError {
    move |source| ConnectionSetupError::InvalidCredential {
        credential: file.name(),
        source,
    }
}
