#![doc = r" Plugin connection settings: the connection's endpoint and option choices for its connector."]

use std::collections::BTreeMap;

use super::{
    ConfigurationReason, Deserialize, MAX_CONNECTION_ENDPOINT_BYTES, Serialize, bounded_text, fmt,
};

#[doc = r" Credential-free settings of a plugin connection, checked against its connector's manifest"]
#[doc = r" by the application; its CA and credential are connection material."]
#[derive(Clone, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginConnectionConfiguration {
    #[doc = r" The server the connector reaches when its manifest sets `user_endpoint = true`."]
    pub endpoint: Option<String>,
    #[doc = r" The option values the user chose, by declared name; omitted options take their defaults."]
    pub options: BTreeMap<String, String>,
}

impl PluginConnectionConfiguration {
    #[doc = r" Checks the endpoint text bound."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the broken field."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        if let Some(endpoint) = &self.endpoint {
            bounded_text("endpoint", endpoint, MAX_CONNECTION_ENDPOINT_BYTES)?;
        }
        Ok(())
    }
}

impl fmt::Debug for PluginConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PluginConnectionConfiguration(<redacted>)")
    }
}
