#![doc = r" LND connection settings."]

use super::{
    ConfigurationReason, Deserialize, LightningNodeSourceNamespace, MAX_CONNECTION_ENDPOINT_BYTES,
    Serialize, StorageError, bounded_text, fmt,
};
use clams_ledger::OnchainSourceId;

#[doc = r" Closed wire transport selected for one current-format LND connection."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LndTransport {
    #[doc = r" Bounded LND REST JSON sync."]
    Rest,
    #[doc = r" Bounded LND gRPC protobuf sync."]
    Grpc,
    #[doc = r" Bounded LNC mailbox transport carrying the same gRPC protobuf source."]
    Lnc,
}

impl LndTransport {
    #[doc = r" Returns the exact current source identity for this transport."]
    #[must_use]
    pub fn source_version(&self) -> clams_source::SourceVersion {
        match self {
            Self::Rest => clams_source::lnd_rest::source_version(),
            Self::Grpc | Self::Lnc => clams_source::lnd_grpc::source_version(),
        }
    }

    #[doc = r" Returns the exact current normalization identity for this transport."]
    #[doc = r""]
    #[doc = r" REST and gRPC identities are separate namespaces; LNC shares gRPC identity."]
    #[must_use]
    pub const fn normalization_version(&self) -> clams_source::NormalizationVersion {
        match self {
            Self::Rest => clams_source::lnd_rest::normalization_version(),
            Self::Grpc | Self::Lnc => clams_source::lnd_grpc::normalization_version(),
        }
    }

    #[doc = r" Returns the exact prefix binding later-fetch revision authority."]
    #[doc = r""]
    #[doc = r" REST runs keep the historical `lnd-rest-current-state-v1` domain bytes;"]
    #[doc = r" gRPC and LNC runs share a domain separate from REST cursor progress."]
    #[must_use]
    pub const fn revision_domain_prefix(self) -> &'static str {
        match self {
            Self::Rest => "lnd-rest-current-state-v1",
            Self::Grpc | Self::Lnc => "lnd-grpc-current-state-v1",
        }
    }
}

#[doc = r" Credential-free settings for bounded LND sync over the selected transport."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LndConnectionConfiguration {
    #[doc = r" Required wire transport; selects the exact source version for stream identity."]
    pub transport: LndTransport,
    #[doc = r" Bitcoin source that supplies the node wallet's chain history; every node needs one."]
    #[serde(with = "super::super::super::serialization::onchain_source_id")]
    pub onchain_source_id: OnchainSourceId,
    #[doc = r" User-selected LND base endpoint; transport performs semantic parsing."]
    pub endpoint: String,
    #[doc = r" Expected node identity, checked against retained `GetInfo` evidence."]
    pub node_id: bitcoin::secp256k1::PublicKey,
    #[doc = r" Expected Bitcoin network, checked against retained `GetInfo` evidence."]
    pub network: bitcoin::Network,
}

impl LndConnectionConfiguration {
    #[doc = r" Validates storage-level endpoint text."]
    #[doc = r""]
    #[doc = r" The transport crate remains the authority for endpoint URL semantics."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid input for empty, untrimmed, control-bearing or oversized"]
    #[doc = r" endpoint text."]
    pub fn validate(&self) -> Result<(), StorageError> {
        Ok(self.check()?)
    }

    #[doc = r" Checks the endpoint text."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the endpoint field when it is malformed or oversized."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        bounded_text("endpoint", &self.endpoint, MAX_CONNECTION_ENDPOINT_BYTES)
    }

    #[doc = r" Builds the exact live-profile stream identity shared by native streams."]
    #[doc = r""]
    #[doc = r" This derives the exact source version selected by the transport, the"]
    #[doc = r" exact network and canonical node participant; it does not establish"]
    #[doc = r" ownership or validate remote node claims."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings or an invalid source identity."]
    pub fn source_scope(&self) -> Result<crate::api::IngestSourceScope, StorageError> {
        self.validate()?;
        super::lightning_node::node_source_scope(
            "LND",
            &self.transport.source_version(),
            self.network,
            &self.node_id,
        )
    }

    #[doc = r" Builds the stable native node namespace used for durable reservation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings or source authority."]
    pub fn source_namespace(&self) -> Result<LightningNodeSourceNamespace, StorageError> {
        LightningNodeSourceNamespace::try_from_scope(&self.source_scope()?)
    }
}

impl fmt::Debug for LndConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LndConnectionConfiguration(<redacted>)")
    }
}

