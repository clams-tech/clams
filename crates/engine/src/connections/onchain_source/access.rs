#![doc = "Prepared access to an on-chain source: RPC cookie, Electrum or Esplora."]

use super::OnchainSourceError;
use super::{OnchainClient, ResolvedOnchainSource};
use clams_storage_sqlite::api::catalogue::{OnchainSourceSettings, OnchainTls};
use std::{path::Path, time::Duration};

enum RpcCookieSource {
    Runtime,
    Captured(clams_bitcoind::RpcCookie),
}

pub(super) enum PreparedOnchainAccess {
    Esplora {
        endpoint: clams_esplora::Endpoint,
        limits: clams_esplora::Limits,
        tls: Option<OnchainTls>,
    },
    Electrum {
        endpoint: clams_electrum::Endpoint,
        limits: clams_electrum::Limits,
        tls: Option<OnchainTls>,
    },
    BitcoinRpc {
        endpoint: clams_bitcoind::Endpoint,
        limits: clams_bitcoind::Limits,
        cookie: clams_bitcoind::RpcCookie,
    },
}

impl PreparedOnchainAccess {
    pub(super) fn from_source(
        source: &ResolvedOnchainSource,
        max_response_bytes: usize,
    ) -> Result<Self, OnchainSourceError> {
        Self::from_source_with_cookie_source(source, max_response_bytes, RpcCookieSource::Runtime)
    }

    pub(super) fn from_source_with_captured_cookie(
        source: &ResolvedOnchainSource,
        max_response_bytes: usize,
        cookie: clams_bitcoind::RpcCookie,
    ) -> Result<Self, OnchainSourceError> {
        Self::from_source_with_cookie_source(
            source,
            max_response_bytes,
            RpcCookieSource::Captured(cookie),
        )
    }

    fn from_source_with_cookie_source(
        source: &ResolvedOnchainSource,
        max_response_bytes: usize,
        cookie_source: RpcCookieSource,
    ) -> Result<Self, OnchainSourceError> {
        let timeout = Duration::from_secs(source.settings.timeout_seconds());
        match (&source.settings, cookie_source) {
            (OnchainSourceSettings::Esplora(settings), RpcCookieSource::Runtime) => {
                let endpoint = clams_esplora::Endpoint::parse(&settings.url)
                    .or(Err(OnchainSourceError::InvalidConfig))?;
                let limits = clams_esplora::Limits::new(timeout, max_response_bytes)?;
                Ok(Self::Esplora {
                    endpoint,
                    limits,
                    tls: settings.tls.clone(),
                })
            }
            (OnchainSourceSettings::Electrum(settings), RpcCookieSource::Runtime) => {
                let endpoint = clams_electrum::Endpoint::parse(&settings.url)
                    .or(Err(OnchainSourceError::InvalidConfig))?;
                let limits = clams_electrum::Limits::new(timeout, max_response_bytes)?;
                Ok(Self::Electrum {
                    endpoint,
                    limits,
                    tls: settings.tls.clone(),
                })
            }
            (OnchainSourceSettings::BitcoinRpc(settings), cookie_source) => {
                let endpoint = clams_bitcoind::Endpoint::parse(&settings.url)
                    .or(Err(OnchainSourceError::InvalidConfig))?;
                let limits = clams_bitcoind::Limits::new(timeout, max_response_bytes)?;
                let cookie = cookie_source.into_cookie(Path::new(&settings.cookie_path))?;
                Ok(Self::BitcoinRpc {
                    endpoint,
                    limits,
                    cookie,
                })
            }
            (_, RpcCookieSource::Captured(_) | _) => Err(OnchainSourceError::InvalidConfig),
        }
    }

    pub(super) fn into_client(self) -> Result<OnchainClient, OnchainSourceError> {
        match self {
            Self::Esplora {
                endpoint,
                limits,
                tls,
            } => {
                let tls = match tls {
                    Some(OnchainTls::Ca(bytes)) => clams_http::Tls::Preconfigured(Box::new(
                        clams_electrum::tls::with_ca(&bytes)?,
                    )),
                    Some(OnchainTls::Leaf(bytes)) => clams_http::Tls::Preconfigured(Box::new(
                        clams_electrum::tls::with_leaf(&bytes),
                    )),
                    None => clams_http::Tls::WebPki,
                    Some(_) => return Err(OnchainSourceError::InvalidConfig),
                };
                Ok(OnchainClient::Esplora(clams_esplora::Client::new_with_tls(
                    endpoint, limits, tls,
                )))
            }
            Self::Electrum {
                endpoint,
                limits,
                tls,
            } => {
                let client = clams_electrum::Client::new(endpoint, limits);
                let client = match tls {
                    Some(OnchainTls::Ca(bytes)) => {
                        client.with_tls(clams_electrum::tls::with_ca(&bytes)?)
                    }
                    Some(OnchainTls::Leaf(bytes)) => {
                        client.with_tls(clams_electrum::tls::with_leaf(&bytes))
                    }
                    None => client,
                    Some(_) => return Err(OnchainSourceError::InvalidConfig),
                };
                Ok(OnchainClient::Electrum(client))
            }
            Self::BitcoinRpc {
                endpoint,
                limits,
                cookie,
            } => Ok(OnchainClient::BitcoinRpc(
                clams_bitcoind::Client::from_cookie(&endpoint, limits, cookie)?,
            )),
        }
    }
}

impl RpcCookieSource {
    fn into_cookie(self, path: &Path) -> Result<clams_bitcoind::RpcCookie, OnchainSourceError> {
        match self {
            Self::Runtime => Ok(clams_bitcoind::RpcCookie::read(path)?),
            Self::Captured(cookie) => Ok(cookie),
        }
    }
}
