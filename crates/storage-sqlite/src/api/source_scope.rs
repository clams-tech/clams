#![doc = r" The validated scope that identifies an ingest source."]

use super::{
    BitcoinNetwork, MAX_DURABLE_IDENTITY_BYTES, ParticipantId, Serialize, SourceVersion,
    StorageError,
};
use clams_source::SourceProtocol;
use serde::{Deserialize, Deserializer, de};

#[doc = r" Immutable native-source authority for one connection dataset stream."]
#[doc = r""]
#[doc = r" This identifies the source protocol, API compatibility, record encoding,"]
#[doc = r" network, and participant whose cursor advances in the stream. It does not"]
#[doc = r" establish economic ownership or bind normalization policy."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct IngestSourceScope {
    source_version: SourceVersion,
    network: BitcoinNetwork,
    participant: ParticipantId,
}

impl<'de> Deserialize<'de> for IngestSourceScope {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct SourceVersionRepr {
            protocol: SourceProtocol,
            api: String,
            record: u32,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct ScopeRepr {
            source_version: SourceVersionRepr,
            network: BitcoinNetwork,
            participant: ParticipantId,
        }

        let repr = ScopeRepr::deserialize(deserializer)?;
        Self::try_new(
            &SourceVersion {
                protocol: repr.source_version.protocol,
                api: repr.source_version.api,
                record: repr.source_version.record,
            },
            repr.network,
            &repr.participant,
        )
        .map_err(de::Error::custom)
    }
}

impl IngestSourceScope {
    #[doc = r" Validates and copies a native-source authority before preparation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid-input or limit error for an empty, untrimmed,"]
    #[doc = r" control-bearing, or oversized source API label or participant identity."]
    pub fn try_new(
        source_version: &SourceVersion,
        network: BitcoinNetwork,
        participant: &ParticipantId,
    ) -> Result<Self, StorageError> {
        validate_text(
            &source_version.api,
            "source API version",
            "source API version bytes",
        )?;
        validate_text(
            participant.as_str(),
            "source participant",
            "source participant bytes",
        )?;
        Ok(Self {
            source_version: source_version.clone(),
            network,
            participant: participant.clone(),
        })
    }

    #[doc = r" Validates a decoded or otherwise reconstructed source scope."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid-input or limit error when its text is not a bounded"]
    #[doc = r" canonical identity."]
    pub fn validate(&self) -> Result<(), StorageError> {
        validate_text(
            &self.source_version.api,
            "source API version",
            "source API version bytes",
        )?;
        validate_text(
            self.participant.as_str(),
            "source participant",
            "source participant bytes",
        )
    }

    #[doc = r" Returns the protocol, API compatibility, and record encoding identity."]
    #[must_use]
    pub const fn source_version(&self) -> &SourceVersion {
        &self.source_version
    }

    #[doc = r" Returns the Bitcoin network namespace."]
    #[must_use]
    pub const fn network(&self) -> BitcoinNetwork {
        self.network
    }

    #[doc = r" Returns the stable native participant identity."]
    #[must_use]
    pub const fn participant(&self) -> &ParticipantId {
        &self.participant
    }
}

fn validate_text(
    value: &str,
    identity: &'static str,
    resource: &'static str,
) -> Result<(), StorageError> {
    if value.len() > MAX_DURABLE_IDENTITY_BYTES {
        return Err(StorageError::LimitExceeded {
            resource,
            maximum: super::checked_size_u64(
                MAX_DURABLE_IDENTITY_BYTES,
                "durable identity maximum",
            )?,
            actual: super::checked_size_u64(value.len(), "durable identity length")?,
        });
    }
    if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        return Err(StorageError::InvalidInput(format!(
            "{identity} must be nonempty, trimmed, and free of control characters"
        )));
    }
    Ok(())
}

