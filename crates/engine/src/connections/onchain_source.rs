#![doc = "On-chain source clients: opening an Electrum, Esplora or Bitcoin Core client and why it can fail."]

mod access;
mod default_source;
pub use default_source::{DefaultOnchainSourceError, OnchainSourceCandidate};

#[doc = "Why an encrypted on-chain TLS certificate could not be enrolled."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum OnchainTlsError {
    #[doc = "Reading the book's saved proxy settings failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = "The endpoint, Tor proxy, or TLS handshake failed."]
    #[error(transparent)]
    Tls(#[from] clams_electrum::Error),
}

use crate::{Engine, EngineRead};
use clams_ledger::OnchainSourceId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::{
    ConfigurationRule, OnchainChain, OnchainSourceSettings, OnchainTls,
};

impl Engine {
    #[doc = "Captures the certificate presented by an encrypted onchain endpoint before sending application data."]
    #[doc = "# Errors"]
    #[doc = "Returns settings, endpoint, network or handshake failures. Onion endpoints require a saved Tor proxy."]
    pub fn enroll_onchain_tls(
        &self,
        settings: &OnchainSourceSettings,
    ) -> Result<OnchainTls, OnchainTlsError> {
        use std::time::{Duration, Instant};
        let deadline = Instant::now()
            .checked_add(Duration::from_secs(settings.timeout_seconds()))
            .ok_or(clams_electrum::Error::InvalidLimits)?;
        let proxy = self.read()?.settings()?.tor_proxy;
        Ok(OnchainTls::Leaf(clams_electrum::tls::presented_leaf(
            settings.target(),
            proxy.as_ref(),
            deadline,
        )?))
    }
}

#[doc = "Reads the additional CA certificate from an onchain PEM file."]
#[doc = "# Errors"]
#[doc = "Returns a certificate configuration error for an unusable CA certificate."]
pub fn onchain_tls_ca(pem: &[u8]) -> Result<OnchainTls, clams_electrum::Error> {
    clams_electrum::tls::read_ca(pem).map(OnchainTls::Ca)
}

#[doc = " Why a client for an on-chain source could not be opened."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum OnchainSourceError {
    #[doc = " The source settings or transport bounds are invalid."]
    #[error("on-chain source settings are invalid")]
    InvalidConfig,
    #[doc = " The Esplora client could not be set up."]
    #[error("Esplora client setup failed")]
    Esplora(#[from] clams_esplora::Error),
    #[doc = " The Electrum client could not be set up."]
    #[error("Electrum client setup failed")]
    Electrum(#[from] clams_electrum::Error),
    #[doc = " The Bitcoin Core client could not be set up."]
    #[error("Bitcoin Core client setup failed")]
    Bitcoind(#[from] clams_bitcoind::Error),
}

#[doc = " One source definition and catalogue revision resolved from a committed view."]
#[doc = ""]
#[doc = " The settings contain provider endpoints and may include a credential file path;"]
#[doc = " callers must keep this value in runtime memory and must not format or serialize it."]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ResolvedOnchainSource {
    pub(crate) id: OnchainSourceId,
    pub(crate) revision: Revision,
    pub(crate) chain: OnchainChain,
    pub(crate) settings: OnchainSourceSettings,
}

impl ResolvedOnchainSource {
    #[doc = " Requires the source to serve the chain the connection reads."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects a source registered for another chain."]
    pub(crate) fn require_chain(
        &self,
        expected: OnchainChain,
    ) -> Result<(), crate::connections::ConfigurationRejection> {
        if self.chain == expected {
            Ok(())
        } else {
            Err(crate::connections::ConfigurationRejection::new(
                ConfigurationRule::WrongChainOnchainSource { expected }.into(),
            ))
        }
    }
}

#[doc = " One reusable bounded client built from a validated provider run and its live source."]
pub(crate) enum OnchainClient {
    Esplora(clams_esplora::Client),
    Electrum(clams_electrum::Client),
    BitcoinRpc(clams_bitcoind::Client),
}

impl OnchainClient {
    #[doc = "Applies the book's saved proxy to an already prepared client."]
    pub(crate) fn with_proxy(
        self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<Self, OnchainSourceError> {
        Ok(match self {
            Self::Electrum(client) => Self::Electrum(client.with_proxy(proxy)),
            Self::Esplora(client) => Self::Esplora(client.with_proxy(proxy)?),
            Self::BitcoinRpc(client) => Self::BitcoinRpc(client.with_proxy(proxy)?),
        })
    }
}

#[doc = " Opens a client for source-backed operations with the source's own per-request timeout"]
#[doc = " and the caller's response bound."]
#[doc = " Callers must fence the source revision around the operation."]
#[doc = ""]
#[doc = " # Errors"]
#[doc = " Rejects an invalid response bound, source endpoints, missing RPC cookie files or client setup."]
pub(crate) fn open_onchain_source_client(
    source: &ResolvedOnchainSource,
    max_response_bytes: usize,
) -> Result<OnchainClient, OnchainSourceError> {
    access::PreparedOnchainAccess::from_source(source, max_response_bytes)?.into_client()
}

#[doc = " Opens a source-backed RPC client with a cookie already captured by the"]
#[doc = " owning runtime-material path."]
pub(crate) fn open_onchain_source_client_with_captured_cookie(
    source: &ResolvedOnchainSource,
    max_response_bytes: usize,
    cookie: clams_bitcoind::RpcCookie,
) -> Result<OnchainClient, OnchainSourceError> {
    access::PreparedOnchainAccess::from_source_with_captured_cookie(
        source,
        max_response_bytes,
        cookie,
    )?
    .into_client()
}

#[doc = " Resolves an explicit catalogue source from the caller's committed read view."]
#[doc = ""]
#[doc = " # Errors"]
#[doc = " Returns a safe missing-dependency error when the ID is absent, malformed stored"]
#[doc = " source data, or an underlying catalogue read failure."]
pub(crate) fn resolve_onchain_source(
    read: &EngineRead<'_>,
    id: OnchainSourceId,
) -> Result<ResolvedOnchainSource, StorageError> {
    let record = read
        .onchain_source(id)?
        .ok_or_else(|| StorageError::MissingDependency("onchain source".to_owned()))?;
    record.validate()?;
    if record.definition.id != id {
        return Err(StorageError::Corruption(
            "onchain source identity does not match its catalogue key".to_owned(),
        ));
    }
    Ok(ResolvedOnchainSource {
        id,
        revision: record.revision,
        chain: record.definition.chain,
        settings: record.definition.settings,
    })
}

#[doc = " Resolves the source a connection's settings name and requires it to serve `chain`."]
#[doc = ""]
#[doc = " # Errors"]
#[doc = " Rejects a source that is not registered or that serves another chain."]
pub(crate) fn configured_source(
    read: &EngineRead<'_>,
    id: OnchainSourceId,
    chain: OnchainChain,
) -> Result<ResolvedOnchainSource, crate::connections::ConfigurationRejection> {
    let source = resolve_onchain_source(read, id).map_err(
        crate::connections::ConfigurationRejection::caused(
            ConfigurationRule::UnregisteredOnchainSource,
        ),
    )?;
    source.require_chain(chain)?;
    Ok(source)
}
