#![doc = r" Core Lightning connection settings."]

use super::{
    ConfigurationReason, Deserialize, LightningNodeSourceNamespace, MAX_CONNECTION_ENDPOINT_BYTES,
    Serialize, StorageError, bounded_text, fmt,
};
use clams_ledger::OnchainSourceId;

#[doc = r" Network protocol used for bounded Core Lightning sync."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[non_exhaustive]
#[serde(rename_all = "lowercase")]
pub enum CoreLnTransport {
    #[doc = r" Read-only CLN REST JSON."]
    Rest,
    #[doc = r" Read-only Commando over a BOLT 8 Noise connection."]
    Commando,
}

#[doc = r" Credential-free settings for bounded Core Lightning sync."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CoreLnConnectionConfiguration {
    #[doc = r" Exact wire transport selected for this connection."]
    pub transport: CoreLnTransport,
    #[doc = r" Bitcoin source that supplies the node wallet's chain history; every node needs one."]
    #[serde(with = "super::super::super::serialization::onchain_source_id")]
    pub onchain_source_id: OnchainSourceId,
    #[doc = r" User-selected endpoint for the chosen transport; transport parses it."]
    pub endpoint: String,
    #[doc = r" Expected node identity, checked against retained `GetInfo`."]
    pub node_id: bitcoin::secp256k1::PublicKey,
    #[doc = r" Expected Bitcoin network, checked against retained `GetInfo`."]
    pub network: bitcoin::Network,
}

impl CoreLnConnectionConfiguration {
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

    #[doc = r" Builds the exact live-profile stream identity shared by all native streams."]
    #[doc = r""]
    #[doc = r" This derives source version, exact network and canonical node participant;"]
    #[doc = r" it does not establish ownership or validate remote node claims."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings or an invalid source identity."]
    pub fn source_scope(&self) -> Result<crate::api::IngestSourceScope, StorageError> {
        self.validate()?;
        super::lightning_node::node_source_scope(
            "CoreLn",
            &clams_source::cln_rest::source_version(),
            self.network,
            &self.node_id,
        )
    }

    #[doc = r" Builds the stable protocol, network and native node namespace."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings or source authority."]
    pub fn source_namespace(&self) -> Result<LightningNodeSourceNamespace, StorageError> {
        LightningNodeSourceNamespace::try_from_scope(&self.source_scope()?)
    }
}

impl fmt::Debug for CoreLnConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CoreLnConnectionConfiguration(<redacted>)")
    }
}
