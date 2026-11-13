#![doc = r" NWC connection settings."]

use super::{ConfigurationReason, FieldProblem, NwcSourceNamespace, StorageError};
use serde::{Deserialize, Serialize};
use std::fmt;

#[doc = r" Credential-free configuration of one NWC wallet service, taken from its pairing string."]
#[doc = r""]
#[doc = r" The relays are canonically validated without network effects. The client secret"]
#[doc = r" is private connection material and the wallet's network is a synced fact; neither"]
#[doc = r" is part of this configuration. Positional pages and omitted records cannot"]
#[doc = r" establish historical completeness."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NwcConnectionConfiguration {
    #[doc = r" Exact wallet-service and client public keys."]
    pub namespace: NwcSourceNamespace,
    #[doc = r" Distinct canonical WSS relays in pairing order, without embedded credentials."]
    pub relays: Vec<clams_source::nwc::RelayEndpoint>,
}

impl NwcConnectionConfiguration {
    #[doc = r" Validates the relay set independently of remote availability."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty, oversized or repeating relay set."]
    pub fn validate(&self) -> Result<(), StorageError> {
        Ok(self.check()?)
    }

    #[doc = r" Checks the relay set, naming the broken field."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the relay-count or repeated-relay reason."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        let count = self.relays.len();
        if count == 0 || count > clams_source::nwc::MAX_RELAYS {
            return Err(ConfigurationReason::field(
                "relays",
                FieldProblem::Entries {
                    min: 1,
                    max: u64::try_from(clams_source::nwc::MAX_RELAYS).unwrap_or(u64::MAX),
                },
            ));
        }
        let distinct = self
            .relays
            .iter()
            .enumerate()
            .all(|(index, relay)| !self.relays.iter().take(index).any(|prior| prior == relay));
        if !distinct {
            return Err(ConfigurationReason::field(
                "relays",
                FieldProblem::Format {
                    expected: "distinct wss:// relays",
                },
            ));
        }
        Ok(())
    }

    #[doc = r" Returns the exact durable source namespace."]
    #[must_use]
    pub const fn source_namespace(&self) -> &NwcSourceNamespace {
        &self.namespace
    }
}

impl fmt::Debug for NwcConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NwcConnectionConfiguration(<redacted>)")
    }
}

