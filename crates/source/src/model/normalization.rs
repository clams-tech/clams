#![doc = "Normalization version and Bitcoin network of source records."]
use super::{AttributionRole, Deserialize, Serialize};
use crate::ParticipantId;

#[doc = r" Versions that can independently invalidate normalization."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NormalizationVersion {
    #[doc = r" Source decoder version."]
    pub decoder: u32,
    #[doc = r" Canonical schema version."]
    pub schema: u32,
    #[doc = r" Enrichment and conflict policy version."]
    pub policy: u32,
    #[doc = r" Ownership-evidence input version."]
    pub ownership: u32,
}

#[doc = r" A Bitcoin chain namespace used in stable canonical identities."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BitcoinNetwork {
    #[doc = r" Bitcoin mainnet."]
    Bitcoin,
    #[doc = r" Legacy public testnet."]
    Testnet,
    #[doc = r" Public testnet4."]
    Testnet4,
    #[doc = r" Signet."]
    Signet,
    #[doc = r" Local regression-test network."]
    Regtest,
}

impl From<bitcoin::Network> for BitcoinNetwork {
    fn from(network: bitcoin::Network) -> Self {
        match network {
            bitcoin::Network::Bitcoin => Self::Bitcoin,
            bitcoin::Network::Testnet => Self::Testnet,
            bitcoin::Network::Testnet4 => Self::Testnet4,
            bitcoin::Network::Signet => Self::Signet,
            bitcoin::Network::Regtest => Self::Regtest,
        }
    }
}

impl BitcoinNetwork {
    #[doc = r" Returns the stable snake-case label, the same text serde writes."]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bitcoin => "bitcoin",
            Self::Testnet => "testnet",
            Self::Testnet4 => "testnet4",
            Self::Signet => "signet",
            Self::Regtest => "regtest",
        }
    }
}

#[doc = r" Explicit facts required to derive a record's canonical identity."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizationContext {
    #[doc = "Protocol that defines the record identity within this participant."]
    pub protocol: super::SourceProtocol,
    #[doc = r" Stable Lightning participant identity."]
    pub participant: ParticipantId,
    #[doc = r" Bitcoin network namespace."]
    pub network: BitcoinNetwork,
    #[doc = r" Decoder, schema, enrichment-policy, and ownership-input versions."]
    pub version: NormalizationVersion,
    #[doc = r" Explicitly evidenced connection relationship."]
    pub attribution: AttributionRole,
}
