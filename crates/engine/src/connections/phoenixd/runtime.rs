#![doc = "Builds a Phoenixd sync session's runtime-only client access from a limited-access password and checks that access still matches the session's connection, generation and revision."]

use super::{PhoenixdConnectionError, PhoenixdRuntimeAccess, PhoenixdSyncSession};
use crate::cause::because;

pub(crate) struct PreparedPhoenixdRuntimeAccess {
    connection_id: clams_ledger::ConnectionId,
    connection_generation: clams_ledger::Generation,
    configuration_revision: clams_ledger::Revision,
    access: clams_phoenixd::ClientAccess,
}

impl PreparedPhoenixdRuntimeAccess {
    pub(crate) fn prepare(
        session: &PhoenixdSyncSession,
        password: &str,
        additional_ca_pem: Option<&[u8]>,
    ) -> Result<Self, PhoenixdConnectionError> {
        Ok(Self {
            connection_id: session.state.connection.id,
            connection_generation: session.state.connection.generation,
            configuration_revision: session.state.configuration.revision,
            access: client_access(&session.state.settings, password, additional_ca_pem)?,
        })
    }

    pub(crate) fn into_runtime_access(
        self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<PhoenixdRuntimeAccess, PhoenixdConnectionError> {
        let client = clams_phoenixd::Client::from_access(self.access)
            .with_proxy(proxy)
            .map_err(because(
                PhoenixdConnectionError::InvalidTransportConfiguration,
            ))?;
        Ok(PhoenixdRuntimeAccess {
            connection_id: self.connection_id,
            connection_generation: self.connection_generation,
            configuration_revision: self.configuration_revision,
            client,
        })
    }
}

impl PhoenixdSyncSession {
    #[doc = r" Builds runtime-only HTTP access from an asserted limited-access password."]
    #[doc = r""]
    #[doc = r" Calling this method is the caller's explicit assertion that `password`"]
    #[doc = r" came from Phoenixd's limited-access password setting. Phoenixd does not"]
    #[doc = r" expose remote scope introspection, so the assertion cannot be verified."]
    #[doc = r" No network request is made and no secret or certificate byte is retained"]
    #[doc = r" by the session or durable store."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid credentials, endpoint, limits, CA bytes, or client setup."]
    pub fn runtime_access(
        &self,
        password: &str,
        additional_ca_pem: Option<&[u8]>,
    ) -> Result<PhoenixdRuntimeAccess, PhoenixdConnectionError> {
        let prepared =
            super::PreparedPhoenixdRuntimeAccess::prepare(self, password, additional_ca_pem)?;
        prepared.into_runtime_access(None)
    }
}

pub(super) fn validate_access(
    session: &PhoenixdSyncSession,
    access: &PhoenixdRuntimeAccess,
) -> Result<(), PhoenixdConnectionError> {
    if access.connection_id != session.state.connection.id
        || access.connection_generation != session.state.connection.generation
        || access.configuration_revision != session.state.configuration.revision
    {
        return Err(PhoenixdConnectionError::StaleSession);
    }
    Ok(())
}

#[doc = r" Builds Phoenixd client access from `settings`, a limited-access password and optional CA,"]
#[doc = r" without network I/O."]
pub(super) fn client_access(
    settings: &clams_storage_sqlite::api::catalogue::PhoenixdConnectionConfiguration,
    password: &str,
    additional_ca_pem: Option<&[u8]>,
) -> Result<clams_phoenixd::ClientAccess, PhoenixdConnectionError> {
    let transport_trust = match additional_ca_pem {
        Some(bytes) if !bytes.is_empty() && bytes.len() <= clams_phoenixd::MAX_TLS_PEM_BYTES => {
            clams_phoenixd::Trust::AdditionalPem(bytes)
        }
        Some(_) => return Err(PhoenixdConnectionError::InvalidTransportConfiguration),
        None => clams_phoenixd::Trust::WebPki,
    };
    let credential = clams_phoenixd::AssertedLimitedAccessCredential::new(password)
        .map_err(because(PhoenixdConnectionError::InvalidCredential))?;
    let endpoint = clams_phoenixd::Endpoint::parse(&settings.endpoint)
        .map_err(because(PhoenixdConnectionError::InvalidConfiguration))?;
    let limits = clams_phoenixd::Limits::new(super::REQUEST_TIMEOUT, super::MAX_RESPONSE_BYTES)
        .map_err(because(PhoenixdConnectionError::InvalidConfiguration))?;
    clams_phoenixd::ClientAccess::new(endpoint, credential, limits, transport_trust).map_err(
        because(PhoenixdConnectionError::InvalidTransportConfiguration),
    )
}
