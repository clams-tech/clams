#![doc = r" Connection configuration records and source overrides."]

use super::{
    ConnectionId, Deserialize, Revision, Serialize, StorageError, connection_id, invalid,
    required_option, revision, text,
};
use std::fmt;

mod sync_state;
pub use sync_state::ConnectionSyncState;
mod settings;
pub use settings::*;

#[doc = r" Maximum UTF-8 byte length of a connection label."]
pub const MAX_CONNECTION_LABEL_BYTES: usize = 512;
#[doc = r" Maximum UTF-8 byte length of an opaque configuration reference."]
pub const MAX_CONFIG_REFERENCE_BYTES: usize = 1024;
#[doc = r" Maximum UTF-8 byte length of an application source override."]
pub const MAX_SOURCE_OVERRIDE_BYTES: usize = 256;

#[doc = r" Application-owned source selection override, independent of authentication."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SourceOverride {
    #[doc = r" Opaque source identity selected by the embedding application for this connection."]
    pub source_id: String,
}
#[doc = r" Configuration fields; credentials remain owned by the embedding application."]
#[non_exhaustive]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionConfiguration {
    #[serde(with = "connection_id")]
    #[doc = r" Stable connection identity to which this configuration belongs."]
    pub connection_id: ConnectionId,
    #[doc = r" Application-facing connection label."]
    pub label: String,
    #[doc = r" Opaque reference to application-owned configuration outside this storage record."]
    pub config_reference: String,
    #[doc = r" Optional application-selected source identity, separate from credentials."]
    pub source_override: Option<SourceOverride>,
    #[serde(deserialize_with = "required_option")]
    #[doc = r" Optional typed, credential-free settings for the immutable connection kind."]
    pub settings: Option<ConnectionSettings>,
}
impl ConnectionConfiguration {
    #[doc = r" Builds a connection configuration without a source override or typed settings."]
    #[must_use]
    pub fn new(
        connection_id: ConnectionId,
        label: impl Into<String>,
        config_reference: impl Into<String>,
    ) -> Self {
        Self {
            connection_id,
            label: label.into(),
            config_reference: config_reference.into(),
            source_override: None,
            settings: None,
        }
    }

    #[doc = r" Sets the optional application-selected source override."]
    #[must_use]
    pub fn with_source_override(mut self, source_override: SourceOverride) -> Self {
        self.source_override = Some(source_override);
        self
    }

    #[doc = r" Sets the optional typed, credential-free connection settings."]
    #[must_use]
    pub fn with_settings(mut self, settings: ConnectionSettings) -> Self {
        self.settings = Some(settings);
        self
    }

    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for empty, oversized, or control-containing labels, configuration references, or source overrides."]
    pub fn validate(&self) -> Result<(), StorageError> {
        text("connection label", &self.label, MAX_CONNECTION_LABEL_BYTES)?;
        validate_configuration_reference(&self.config_reference)?;
        if let Some(value) = &self.source_override {
            text(
                "source override id",
                &value.source_id,
                MAX_SOURCE_OVERRIDE_BYTES,
            )?;
        }
        if let Some(settings) = &self.settings {
            settings.validate()?;
        }
        Ok(())
    }

    #[doc = r" Validates that typed settings belong to the immutable connection kind."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid input when settings target another connection capability."]
    pub fn validate_for_kind(&self, kind: crate::api::ConnectionKind) -> Result<(), StorageError> {
        self.validate()?;
        let expected = match self.settings {
            Some(ConnectionSettings::Nwc(_)) => Some(crate::api::ConnectionKind::Nwc),
            Some(ConnectionSettings::CoreLn(_)) => Some(crate::api::ConnectionKind::CoreLn),
            Some(ConnectionSettings::Lnd(_)) => Some(crate::api::ConnectionKind::Lnd),
            Some(ConnectionSettings::Phoenixd(_)) => Some(crate::api::ConnectionKind::Phoenixd),
            Some(ConnectionSettings::LiquidDescriptor(_)) => {
                Some(crate::api::ConnectionKind::LiquidDescriptor)
            }
            Some(ConnectionSettings::BitcoinAddress(_)) => {
                Some(crate::api::ConnectionKind::Address)
            }
            Some(ConnectionSettings::BitcoinXpub(_)) => Some(crate::api::ConnectionKind::XPub),
            Some(ConnectionSettings::BitcoinDescriptor(_)) => {
                Some(crate::api::ConnectionKind::Descriptor)
            }
            Some(ConnectionSettings::Plugin(_)) => Some(crate::api::ConnectionKind::Plugin),
            Some(ConnectionSettings::Custom(_)) => Some(crate::api::ConnectionKind::Custom),
            None => None,
        };
        if expected.is_some_and(|expected| expected != kind) {
            return Err(invalid("typed settings do not match the connection kind"));
        }
        Ok(())
    }
}

impl fmt::Debug for ConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConnectionConfiguration")
            .field("connection_id", &self.connection_id)
            .field("label", &self.label)
            .field("config_reference", &self.config_reference)
            .field("source_override", &self.source_override)
            .field("settings", &self.settings.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

pub(crate) fn validate_configuration_reference(value: &str) -> Result<(), StorageError> {
    text(
        "connection configuration reference",
        value,
        MAX_CONFIG_REFERENCE_BYTES,
    )
}
#[doc = r" The configuration revision is independent of successful sync and source checkpoints."]
#[non_exhaustive]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConnectionConfigurationRecord {
    #[doc = r" Current configuration for this connection."]
    pub configuration: ConnectionConfiguration,
    #[doc = r" Configuration revision, independent of sync progress."]
    pub revision: Revision,
}
impl ConnectionConfigurationRecord {
    #[doc = r" Pairs a connection configuration with its storage revision."]
    #[must_use]
    pub const fn new(configuration: ConnectionConfiguration, revision: Revision) -> Self {
        Self {
            configuration,
            revision,
        }
    }

    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for invalid configuration fields, revisions, or connection generations."]
    pub fn validate(&self) -> Result<(), StorageError> {
        self.configuration.validate()?;
        revision(self.revision)?;
        Ok(())
    }
}

