#![doc = r" Lightning node source namespace shared by node connections."]

use super::{Deserialize, Serialize, StorageError, invalid};
use std::str::FromStr as _;

#[doc = r" Stable native Lightning node namespace reserved to one source connection."]
#[doc = r""]
#[doc = r" Protocol is part of the key. API and record versions are exact first-claim"]
#[doc = r" evidence, but may evolve without changing the native node namespace."]
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LightningNodeSourceNamespace {
    protocol: clams_source::SourceProtocol,
    network: clams_source::BitcoinNetwork,
    participant: clams_source::ParticipantId,
}

impl LightningNodeSourceNamespace {
    #[doc = r" Derives the stable namespace from a validated native Lightning source scope."]
    #[doc = r""]
    #[doc = r" Parsable public keys are canonicalized. Opaque participant labels remain"]
    #[doc = r" exact caller assertions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed retained source authority."]
    pub fn try_from_scope(scope: &crate::api::IngestSourceScope) -> Result<Self, StorageError> {
        scope.validate()?;
        match scope.source_version().protocol {
            clams_source::SourceProtocol::Cln => {
                Self::from_valid_scope(scope, clams_source::SourceProtocol::Cln)
            }
            clams_source::SourceProtocol::Lnd => {
                Self::from_valid_scope(scope, clams_source::SourceProtocol::Lnd)
            }
            clams_source::SourceProtocol::Phoenixd => {
                Self::from_valid_scope(scope, clams_source::SourceProtocol::Phoenixd)
            }
            clams_source::SourceProtocol::Nwc => Err(invalid(
                "NWC service/client namespaces are not Lightning node namespaces",
            )),
        }
    }

    fn from_valid_scope(
        scope: &crate::api::IngestSourceScope,
        protocol: clams_source::SourceProtocol,
    ) -> Result<Self, StorageError> {
        let participant =
            match bitcoin::secp256k1::PublicKey::from_str(scope.participant().as_str()) {
                Ok(key) => clams_source::ParticipantId::new(&key.to_string()).map_err(
                    StorageError::invalid_because("invalid canonical Lightning node participant"),
                )?,
                Err(bitcoin::secp256k1::Error::InvalidPublicKey) => scope.participant().clone(),
                Err(error) => {
                    return Err(StorageError::invalid_because(
                        "invalid canonical Lightning node participant",
                    )(error));
                }
            };
        Ok(Self {
            protocol,
            network: scope.network(),
            participant,
        })
    }

    #[doc = r" Returns the source protocol namespace."]
    #[must_use]
    pub const fn protocol(&self) -> clams_source::SourceProtocol {
        self.protocol
    }

    #[doc = r" Returns the Bitcoin network namespace."]
    #[must_use]
    pub const fn network(&self) -> clams_source::BitcoinNetwork {
        self.network
    }

    #[doc = r" Returns the stable native node participant."]
    #[must_use]
    pub const fn participant(&self) -> &clams_source::ParticipantId {
        &self.participant
    }
}

#[doc = r" Builds the stream identity of a native Lightning node from its settings facts."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a malformed participant identity or an invalid source scope."]
pub(super) fn node_source_scope(
    label: &str,
    version: &clams_source::SourceVersion,
    network: bitcoin::Network,
    node_id: &impl std::fmt::Display,
) -> Result<crate::api::IngestSourceScope, StorageError> {
    let network = match network {
        bitcoin::Network::Bitcoin => clams_source::BitcoinNetwork::Bitcoin,
        bitcoin::Network::Testnet => clams_source::BitcoinNetwork::Testnet,
        bitcoin::Network::Testnet4 => clams_source::BitcoinNetwork::Testnet4,
        bitcoin::Network::Signet => clams_source::BitcoinNetwork::Signet,
        bitcoin::Network::Regtest => clams_source::BitcoinNetwork::Regtest,
    };
    let participant = clams_source::ParticipantId::new(&node_id.to_string()).map_err(
        StorageError::invalid_because(format!("invalid {label} participant")),
    )?;
    crate::api::IngestSourceScope::try_new(version, network, &participant)
}

