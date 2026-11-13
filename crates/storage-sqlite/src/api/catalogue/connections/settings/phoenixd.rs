#![doc = r" Phoenixd connection settings."]

use super::{
    ConfigurationReason, Deserialize, LightningNodeSourceNamespace, MAX_CONNECTION_ENDPOINT_BYTES,
    Serialize, StorageError, bounded_text, fmt, within,
};

#[doc = r" Credential-free settings for Phoenixd native sync."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PhoenixdConnectionConfiguration {
    #[doc = r" User-selected Phoenixd API root; the transport performs semantic parsing."]
    pub endpoint: String,
    #[doc = r" Node identity that names this connection's native source namespace."]
    pub node_id: bitcoin::PublicKey,
    #[doc = r" Bitcoin network that names this connection's native source namespace."]
    pub network: bitcoin::Network,
    #[doc = r" Inclusive native payment-history lower bound in Unix milliseconds."]
    pub history_from_millis: u64,
}

impl PhoenixdConnectionConfiguration {
    #[doc = r" Validates credential-free endpoint text and history start."]
    #[doc = r""]
    #[doc = r" The transport crate remains the authority for endpoint URL semantics."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed endpoint text or an out-of-range history start."]
    pub fn validate(&self) -> Result<(), StorageError> {
        Ok(self.check()?)
    }

    #[doc = r" Checks endpoint text and history start."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken field or rule."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        bounded_text("endpoint", &self.endpoint, MAX_CONNECTION_ENDPOINT_BYTES)?;
        within(
            "history_from_millis",
            self.history_from_millis,
            0,
            i64::MAX.unsigned_abs(),
        )
    }

    #[doc = r" Builds the exact review-only source identity shared by this native run."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid settings or a malformed participant identity."]
    pub fn source_scope(&self) -> Result<crate::api::IngestSourceScope, StorageError> {
        self.validate()?;
        super::lightning_node::node_source_scope(
            "Phoenixd",
            &clams_source::phoenixd_native::source_version(
                clams_source::phoenixd_native::Profile::PhoenixdV091,
            ),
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

impl fmt::Debug for PhoenixdConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PhoenixdConnectionConfiguration(<redacted>)")
    }
}
