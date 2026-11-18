#![doc = r" On-chain source definitions, endpoint rules and cursors."]

use super::{
    Deserialize, Revision, Serialize, StorageError, invalid, onchain_source_id, revision, text,
};
use clams_ledger::OnchainSourceId;
use clams_source::bitcoin_rpc::{
    BitcoinRpcEndpoint, MAX_BITCOIN_RPC_COOKIE_PATH_BYTES, MAX_BITCOIN_RPC_ENDPOINT_BYTES,
};
use clams_source::electrum::{ElectrumEndpoint, MAX_ELECTRUM_ENDPOINT_BYTES};
use clams_source::esplora::{EsploraEndpoint, MAX_ESPLORA_ENDPOINT_BYTES};
use std::fmt;

#[doc = r" Maximum UTF-8 length of an onchain source label."]
pub const MAX_ONCHAIN_SOURCE_LABEL_BYTES: usize = 512;
#[doc = r" Maximum per-request timeout in seconds accepted by catalogue settings."]
pub const MAX_ONCHAIN_SOURCE_TIMEOUT_SECONDS: u64 = 60;
#[doc = r" Per-request timeout in seconds when the caller omits an override."]
pub const DEFAULT_ONCHAIN_SOURCE_TIMEOUT_SECONDS: u64 = 10;

#[doc = r" Append-only Bitcoin onchain backend kind. Later kinds must be added at the end."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OnchainSourceKind {
    #[doc = r" Bitcoin Electrum TCP or TLS server."]
    Electrum,
    #[doc = r" Bitcoin Core JSON-RPC HTTP or HTTPS server."]
    BitcoinRpc,
    #[doc = r" Bitcoin Esplora HTTP(S) REST server."]
    Esplora,
}

impl OnchainSourceKind {
    #[doc = r" Every kind, in declaration order."]
    pub const ALL: [Self; 3] = [Self::Electrum, Self::BitcoinRpc, Self::Esplora];

    #[doc = r" Stable kind token used by CLI and listings."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Electrum => "electrum",
            Self::BitcoinRpc => "bitcoin-rpc",
            Self::Esplora => "esplora",
        }
    }
}

#[doc = r" The chain an onchain source serves."]
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OnchainChain {
    #[doc = r" Bitcoin, read by address, xpub, descriptor and Lightning node connections."]
    #[default]
    Bitcoin,
    #[doc = r" Liquid, read by Liquid descriptor connections."]
    Liquid,
}

impl OnchainChain {
    #[doc = r" Stable chain token used by CLI and listings."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bitcoin => "bitcoin",
            Self::Liquid => "liquid",
        }
    }
}

impl fmt::Display for OnchainChain {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

fn debug_without_credentials(
    formatter: &mut fmt::Formatter<'_>,
    name: &str,
    timeout_seconds: u64,
) -> fmt::Result {
    formatter
        .debug_struct(name)
        .field("timeout_seconds", &timeout_seconds)
        .finish_non_exhaustive()
}

struct EndpointRules {
    max_bytes: usize,
    family: &'static str,
}

fn validate_endpoint<E: fmt::Display>(
    url: &str,
    timeout_seconds: u64,
    rules: &EndpointRules,
    parse: impl FnOnce(&str) -> Result<String, E>,
) -> Result<(), StorageError> {
    if url.len() > rules.max_bytes {
        return Err(invalid("onchain source URL exceeds the endpoint bound"));
    }
    let canonical = parse(url).map_err(|source| {
        invalid(format!(
            "onchain source URL is not a canonical {} endpoint: {source}",
            rules.family
        ))
    })?;
    if canonical != url {
        return Err(invalid(format!(
            "onchain source URL must be stored in canonical {} form",
            rules.family
        )));
    }
    if timeout_seconds == 0 || timeout_seconds > MAX_ONCHAIN_SOURCE_TIMEOUT_SECONDS {
        return Err(invalid("onchain source timeout is out of range"));
    }
    Ok(())
}

#[doc = r" Credential-bearing Electrum settings stored in the private local root."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ElectrumSourceSettings {
    #[doc = r" Canonical TCP or TLS endpoint for the Electrum server."]
    pub url: String,
    #[doc = r" Per-request timeout in seconds, bounded by the catalogue contract."]
    pub timeout_seconds: u64,
}

impl ElectrumSourceSettings {
    fn validate(&self) -> Result<(), StorageError> {
        validate_endpoint(
            &self.url,
            self.timeout_seconds,
            &EndpointRules {
                max_bytes: MAX_ELECTRUM_ENDPOINT_BYTES,
                family: "Electrum",
            },
            |url| ElectrumEndpoint::parse(url).map(|endpoint| endpoint.as_str().to_owned()),
        )
    }

    #[doc = r" Backend kind for this settings payload."]
    #[must_use]
    pub const fn kind(&self) -> OnchainSourceKind {
        OnchainSourceKind::Electrum
    }
}

impl fmt::Debug for ElectrumSourceSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        debug_without_credentials(formatter, "ElectrumSourceSettings", self.timeout_seconds)
    }
}

#[doc = r" Credential-location Bitcoin Core RPC settings stored in the private local root."]
#[doc = r""]
#[doc = r" Cookie contents are never stored; only the filesystem path is retained."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BitcoinRpcSourceSettings {
    #[doc = r" Canonical HTTP(S) endpoint for Bitcoin Core JSON-RPC."]
    pub url: String,
    #[doc = r" Per-request timeout in seconds, bounded by the catalogue contract."]
    pub timeout_seconds: u64,
    #[doc = r" Local filesystem path to the RPC cookie; cookie contents are not stored here."]
    pub cookie_path: String,
}

impl BitcoinRpcSourceSettings {
    fn validate(&self) -> Result<(), StorageError> {
        validate_endpoint(
            &self.url,
            self.timeout_seconds,
            &EndpointRules {
                max_bytes: MAX_BITCOIN_RPC_ENDPOINT_BYTES,
                family: "Bitcoin Core RPC",
            },
            |url| BitcoinRpcEndpoint::parse(url).map(|endpoint| endpoint.as_str().to_owned()),
        )?;
        let path = self.cookie_path.trim();
        if path.is_empty()
            || path.len() > MAX_BITCOIN_RPC_COOKIE_PATH_BYTES
            || path != self.cookie_path
            || path.contains('\0')
        {
            return Err(invalid("onchain source cookie path is invalid"));
        }
        Ok(())
    }

    #[doc = r" Backend kind for this settings payload."]
    #[must_use]
    pub const fn kind(&self) -> OnchainSourceKind {
        OnchainSourceKind::BitcoinRpc
    }
}

impl fmt::Debug for BitcoinRpcSourceSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        debug_without_credentials(formatter, "BitcoinRpcSourceSettings", self.timeout_seconds)
    }
}

#[doc = r" Credential-free Esplora settings stored in the private local root."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EsploraSourceSettings {
    #[doc = r" Canonical HTTP(S) REST endpoint for the Esplora service."]
    pub url: String,
    #[doc = r" Per-request timeout in seconds, bounded by the catalogue contract."]
    pub timeout_seconds: u64,
}

impl EsploraSourceSettings {
    fn validate(&self) -> Result<(), StorageError> {
        validate_endpoint(
            &self.url,
            self.timeout_seconds,
            &EndpointRules {
                max_bytes: MAX_ESPLORA_ENDPOINT_BYTES,
                family: "Esplora",
            },
            |url| EsploraEndpoint::parse(url).map(|endpoint| endpoint.as_str().to_owned()),
        )
    }

    #[doc = r" Backend kind for this settings payload."]
    #[must_use]
    pub const fn kind(&self) -> OnchainSourceKind {
        OnchainSourceKind::Esplora
    }
}

impl fmt::Debug for EsploraSourceSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        debug_without_credentials(formatter, "EsploraSourceSettings", self.timeout_seconds)
    }
}

#[doc = r" Typed onchain source settings. Variants are append-only."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum OnchainSourceSettings {
    #[doc = r" Bitcoin Electrum backend."]
    Electrum(ElectrumSourceSettings),
    #[doc = r" Bitcoin Core JSON-RPC backend."]
    BitcoinRpc(BitcoinRpcSourceSettings),
    #[doc = r" Bitcoin Esplora REST backend."]
    Esplora(EsploraSourceSettings),
}

impl OnchainSourceSettings {
    fn validate(&self) -> Result<(), StorageError> {
        match self {
            Self::Electrum(settings) => settings.validate(),
            Self::BitcoinRpc(settings) => settings.validate(),
            Self::Esplora(settings) => settings.validate(),
        }
    }

    #[doc = r" Backend kind selected by these settings."]
    #[must_use]
    pub const fn kind(&self) -> OnchainSourceKind {
        match self {
            Self::Electrum(settings) => settings.kind(),
            Self::BitcoinRpc(settings) => settings.kind(),
            Self::Esplora(settings) => settings.kind(),
        }
    }

    #[doc = r" Canonical connection target used for uniqueness."]
    #[must_use]
    pub const fn target(&self) -> &str {
        match self {
            Self::Electrum(settings) => settings.url.as_str(),
            Self::BitcoinRpc(settings) => settings.url.as_str(),
            Self::Esplora(settings) => settings.url.as_str(),
        }
    }

    #[doc = r" Caller-selected per-request timeout in seconds."]
    #[must_use]
    pub const fn timeout_seconds(&self) -> u64 {
        match self {
            Self::Electrum(settings) => settings.timeout_seconds,
            Self::BitcoinRpc(settings) => settings.timeout_seconds,
            Self::Esplora(settings) => settings.timeout_seconds,
        }
    }
}

#[doc = r" Application-owned onchain source definition."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OnchainSourceDefinition {
    #[serde(with = "onchain_source_id")]
    #[doc = r" Stable source identity; a retired identity cannot be registered again in this root."]
    pub id: OnchainSourceId,
    #[doc = r" Application-facing source label; it is not used as provider authority."]
    pub label: String,
    #[doc = r" Chain the source serves, fixed when the source is added."]
    pub chain: OnchainChain,
    #[doc = r" Typed backend kind and its canonical connection settings."]
    pub settings: OnchainSourceSettings,
}

impl OnchainSourceDefinition {
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for a blank, oversized, untrimmed, or"]
    #[doc = r" control-bearing label, for settings that fail their backend contract, or"]
    #[doc = r" for a Liquid Bitcoin Core RPC source."]
    pub fn validate(&self) -> Result<(), StorageError> {
        text(
            "onchain source label",
            &self.label,
            MAX_ONCHAIN_SOURCE_LABEL_BYTES,
        )?;
        if self.chain == OnchainChain::Liquid
            && self.settings.kind() == OnchainSourceKind::BitcoinRpc
        {
            return Err(invalid(
                "bitcoin-rpc sources serve only the bitcoin chain; add a liquid source with --kind electrum or esplora",
            ));
        }
        self.settings.validate()
    }
}

#[doc = r" Onchain source definition and revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OnchainSourceRecord {
    #[doc = r" Current source definition retained by the application catalogue."]
    pub definition: OnchainSourceDefinition,
    #[doc = r" Positive per-source revision, advanced by each replacement."]
    pub revision: Revision,
}

impl OnchainSourceRecord {
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for an invalid definition or a zero/out-of-range revision."]
    pub fn validate(&self) -> Result<(), StorageError> {
        self.definition.validate()?;
        revision(self.revision)
    }
}

#[doc = r" Stable identity continuation bound to a committed root revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OnchainSourceCursor {
    #[doc = r" Storage root whose committed catalogue page produced this cursor."]
    pub root_id: String,
    #[doc = r" Root data revision of the committed catalogue snapshot."]
    pub data_revision: Revision,
    #[doc = r" Last source identity emitted by the page, used as the next keyset position."]
    pub after_id: String,
}
