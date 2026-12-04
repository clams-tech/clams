#![doc = r" Relay set, endpoints, trust roots and operation time limits."]
use super::error::RelayConfigError;
use crate::{NwcCredential, NwcPublicConfig};
use clams_source::nwc::Limits;
use clams_source::nwc::MAX_SESSION_CALLS;
use clams_source::nwc::{AuthorizationTtl, RelayEndpoint, RequestTtl};
use serde::{Deserialize, Serialize};
use std::{fmt, time::Duration};
use tokio::time::Instant;
use tokio_rustls::rustls::{
    RootCertStore,
    pki_types::{CertificateDer, pem::PemObject},
};
use tokio_util::sync::CancellationToken;

use clams_source::nwc::MAX_RELAYS;
#[doc = r" Maximum accepted bytes in one caller-supplied additional root bundle."]
pub const MAX_ADDITIONAL_ROOT_PEM_BYTES: usize = 64 * 1024;
const MAX_ROOT_CERTIFICATES: usize = 64;
const MAX_OPERATION_SECONDS: u64 = 30;

#[doc = r" Persistable ordered set of one to four relay endpoints."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<RelayEndpoint>", into = "Vec<RelayEndpoint>")]
pub struct RelaySet(Vec<RelayEndpoint>);

impl RelaySet {
    #[doc = r" Constructs a bounded nonempty relay set."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero relays, more than four relays, or duplicate URLs."]
    pub fn new(relays: Vec<RelayEndpoint>) -> Result<Self, RelayConfigError> {
        if relays.is_empty() || relays.len() > MAX_RELAYS {
            return Err(RelayConfigError::InvalidRelayCount);
        }
        for (index, relay) in relays.iter().enumerate() {
            if relays.iter().take(index).any(|prior| prior == relay) {
                return Err(RelayConfigError::DuplicateRelay);
            }
        }
        Ok(Self(relays))
    }

    #[doc = r" Configured relays in persisted order."]
    #[must_use]
    pub fn as_slice(&self) -> &[RelayEndpoint] {
        &self.0
    }

    pub(crate) fn selected(&self, selection: RelaySelection) -> Option<&RelayEndpoint> {
        self.0.get(usize::from(selection.0))
    }
}

impl TryFrom<Vec<RelayEndpoint>> for RelaySet {
    type Error = RelayConfigError;

    fn try_from(value: Vec<RelayEndpoint>) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<RelaySet> for Vec<RelayEndpoint> {
    fn from(value: RelaySet) -> Self {
        value.0
    }
}

#[doc = r" Checked index selecting one endpoint from a [`RelaySet`]."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelaySelection(u8);

impl RelaySelection {
    #[doc = r" Selects one configured relay by zero-based index."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an index outside the supplied set."]
    pub fn new(index: usize, relays: &RelaySet) -> Result<Self, RelayConfigError> {
        if index >= relays.0.len() {
            return Err(RelayConfigError::InvalidRelaySelection);
        }
        let index = u8::try_from(index).map_err(RelayConfigError::RelaySelectionRange)?;
        Ok(Self(index))
    }
}

#[doc = r" Bounded PEM bytes containing additional trusted root certificates."]
#[derive(Clone, PartialEq, Eq)]
pub struct AdditionalRootPem(Vec<u8>);

impl AdditionalRootPem {
    #[doc = r" Validates borrowed PEM bytes before retaining a copy of the accepted bundle."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed, empty, oversized, or excessive certificate bundles."]
    pub fn parse(bytes: &[u8]) -> Result<Self, RelayConfigError> {
        validate_root_pem(bytes)?;
        Ok(Self(bytes.to_vec()))
    }

    #[doc = r" Validates a nonempty PEM certificate bundle of at most 64 KiB and 64 roots."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed, empty, oversized, or excessive certificate bundles."]
    pub fn new(bytes: Vec<u8>) -> Result<Self, RelayConfigError> {
        validate_root_pem(&bytes)?;
        Ok(Self(bytes))
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }
}

fn validate_root_pem(bytes: &[u8]) -> Result<(), RelayConfigError> {
    if bytes.is_empty() || bytes.len() > MAX_ADDITIONAL_ROOT_PEM_BYTES {
        return Err(RelayConfigError::InvalidRootCertificates);
    }
    let certificates = CertificateDer::pem_slice_iter(bytes)
        .collect::<Result<Vec<_>, _>>()
        .map_err(RelayConfigError::RootCertificatePem)?;
    if certificates.is_empty() || certificates.len() > MAX_ROOT_CERTIFICATES {
        return Err(RelayConfigError::InvalidRootCertificates);
    }
    let mut roots = RootCertStore::empty();
    for certificate in certificates {
        roots
            .add(certificate)
            .map_err(RelayConfigError::RootCertificateRejected)?;
    }
    Ok(())
}

impl fmt::Debug for AdditionalRootPem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AdditionalRootPem")
            .field("bytes", &self.0.len())
            .finish_non_exhaustive()
    }
}

#[doc = r" TLS trust policy retaining normal `WebPKI` hostname and validity checks."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayTrust {
    #[doc = r" Mozilla `WebPKI` roots supplied by `webpki-roots`."]
    WebPki,
    #[doc = r" `WebPKI` roots plus a bounded caller-supplied PEM root bundle."]
    WebPkiWithAdditional(AdditionalRootPem),
}

#[doc = r" Immutable validated settings for one relay session."]
pub struct RelaySettings {
    pub(crate) config: NwcPublicConfig,
    pub(crate) relays: RelaySet,
    pub(crate) trust: RelayTrust,
    pub(crate) authorization_ttl: AuthorizationTtl,
    pub(crate) request_ttl: RequestTtl,
    pub(crate) source_limits: Limits,
}

impl RelaySettings {
    #[doc = r" Combines the exact public authority, relays, TLS roots, lifetimes, and"]
    #[doc = r" source decoder bound used for the entire session."]
    #[must_use]
    pub const fn new(
        config: NwcPublicConfig,
        relays: RelaySet,
        trust: RelayTrust,
        authorization_ttl: AuthorizationTtl,
        request_ttl: RequestTtl,
        source_limits: Limits,
    ) -> Self {
        Self {
            config,
            relays,
            trust,
            authorization_ttl,
            request_ttl,
            source_limits,
        }
    }

    #[doc = r" Public wallet-service configuration bound into this session."]
    #[must_use]
    pub const fn public_config(&self) -> &NwcPublicConfig {
        &self.config
    }

    #[doc = r" Ordered configured relay set."]
    #[must_use]
    pub const fn relays(&self) -> &RelaySet {
        &self.relays
    }
}

impl fmt::Debug for RelaySettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelaySettings")
            .field("config", &self.config)
            .field("relays", &self.relays)
            .field("trust", &self.trust)
            .field("max_session_calls", &MAX_SESSION_CALLS)
            .finish_non_exhaustive()
    }
}

#[doc = r" Borrowed inputs for establishing one bounded relay session."]
pub struct RelayConnectRequest<'a> {
    pub(crate) settings: &'a RelaySettings,
    pub(crate) credential: &'a NwcCredential,
    pub(crate) selected: RelaySelection,
    pub(crate) now_unix: u64,
    pub(crate) deadline: Instant,
    pub(crate) cancel: &'a CancellationToken,
    pub(crate) proxy: Option<&'a clams_source::proxy::TorProxy>,
}

impl<'a> RelayConnectRequest<'a> {
    #[doc = r" Constructs one connection attempt. The deadline must be no more than 30"]
    #[doc = r" seconds after the attempt begins."]
    #[must_use]
    pub const fn new(
        settings: &'a RelaySettings,
        credential: &'a NwcCredential,
        selected: RelaySelection,
        now_unix: u64,
        deadline: Instant,
        cancel: &'a CancellationToken,
        proxy: Option<&'a clams_source::proxy::TorProxy>,
    ) -> Self {
        Self {
            settings,
            credential,
            selected,
            now_unix,
            deadline,
            cancel,
            proxy,
        }
    }

    pub(crate) fn validate_time(&self, started: Instant) -> Result<(), RelayConfigError> {
        if self.now_unix == 0
            || self.deadline <= started
            || self.deadline.duration_since(started) > Duration::from_secs(MAX_OPERATION_SECONDS)
        {
            return Err(RelayConfigError::InvalidOperationTime);
        }
        Ok(())
    }
}

pub(crate) fn validate_call_deadline(
    started: Instant,
    deadline: Instant,
    session_deadline: Instant,
) -> Result<(), RelayConfigError> {
    if deadline <= started
        || deadline > session_deadline
        || deadline.duration_since(started) > Duration::from_secs(MAX_OPERATION_SECONDS)
    {
        return Err(RelayConfigError::InvalidOperationTime);
    }
    Ok(())
}
