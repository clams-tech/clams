#![doc = r" Connection kinds and connection records."]

use super::{
    ConnectionId, Deserialize, Generation, Revision, RootId, Serialize, StorageError,
    connection_id_serde, validate_counter,
};
use std::str::FromStr;

#[doc = r" Immutable sync adapter identity for a connection."]
#[doc = r""]
#[doc = r" This selects the connection capability. It does not authorize a source"]
#[doc = r" decoder for observed bytes."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    #[doc = r" Core Lightning node."]
    #[serde(rename = "core-ln")]
    CoreLn,
    #[doc = r" Lightning Network Daemon node."]
    #[serde(rename = "lnd")]
    Lnd,
    #[doc = r" Nostr Wallet Connect endpoint."]
    #[serde(rename = "nwc")]
    Nwc,
    #[doc = r" Bitcoin extended public key."]
    #[serde(rename = "xpub")]
    XPub,
    #[doc = r" Bitcoin output descriptor."]
    #[serde(rename = "descriptor")]
    Descriptor,
    #[doc = r" Bitcoin address."]
    #[serde(rename = "address")]
    Address,
    #[doc = r" Phoenix export."]
    #[serde(rename = "phoenix")]
    Phoenix,
    #[doc = r" Custom import."]
    #[serde(rename = "custom")]
    Custom,
    #[doc = r" River export."]
    #[serde(rename = "river")]
    River,
    #[doc = r" Liquid output descriptor."]
    #[serde(rename = "liquid-descriptor")]
    LiquidDescriptor,
    #[doc = r" Phoenixd node."]
    #[serde(rename = "phoenixd")]
    Phoenixd,
    #[doc = r" A provider reached through an installed connector plugin, named by the connection's plugin id."]
    #[doc = r" It is not in [`Self::ALL`]: plugin connections cannot be added, configured or synced yet."]
    #[serde(rename = "plugin")]
    Plugin,
}

impl ConnectionKind {
    #[doc = r" Every supported connection kind in canonical discovery order."]
    pub const ALL: [Self; 11] = [
        Self::CoreLn,
        Self::Lnd,
        Self::Nwc,
        Self::XPub,
        Self::Descriptor,
        Self::Address,
        Self::Phoenix,
        Self::Custom,
        Self::River,
        Self::LiquidDescriptor,
        Self::Phoenixd,
    ];

    #[doc = r" Whether this kind has a `connection update` subcommand."]
    #[doc = r""]
    #[doc = r" `Phoenix`, `Custom`, and `River` return `false`. The match names"]
    #[doc = r" every variant and has no wildcard. A `true` result requires a"]
    #[doc = r" `ConfigureCommand` arm; a `false` result must not have one."]
    #[must_use]
    pub const fn has_configure_command(self) -> bool {
        match self {
            Self::CoreLn
            | Self::Lnd
            | Self::Nwc
            | Self::XPub
            | Self::Descriptor
            | Self::Address
            | Self::LiquidDescriptor
            | Self::Phoenixd
            | Self::Plugin => true,
            Self::Phoenix | Self::Custom | Self::River => false,
        }
    }

    #[doc = r" Stable storage and command-line identifier."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CoreLn => "core-ln",
            Self::Lnd => "lnd",
            Self::Nwc => "nwc",
            Self::XPub => "xpub",
            Self::Descriptor => "descriptor",
            Self::Address => "address",
            Self::Phoenix => "phoenix",
            Self::Custom => "custom",
            Self::River => "river",
            Self::LiquidDescriptor => "liquid-descriptor",
            Self::Phoenixd => "phoenixd",
            Self::Plugin => "plugin",
        }
    }
}

impl FromStr for ConnectionKind {
    type Err = StorageError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "core-ln" => Ok(Self::CoreLn),
            "lnd" => Ok(Self::Lnd),
            "nwc" => Ok(Self::Nwc),
            "xpub" => Ok(Self::XPub),
            "descriptor" => Ok(Self::Descriptor),
            "address" => Ok(Self::Address),
            "phoenix" => Ok(Self::Phoenix),
            "custom" => Ok(Self::Custom),
            "river" => Ok(Self::River),
            "liquid-descriptor" => Ok(Self::LiquidDescriptor),
            "phoenixd" => Ok(Self::Phoenixd),
            "plugin" => Ok(Self::Plugin),
            _ => Err(StorageError::InvalidInput(
                "unknown connection kind".to_owned(),
            )),
        }
    }
}

#[doc = r" Current lifecycle and sync identity for a connection."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConnectionRecord {
    #[doc = r" Stable connection identity."]
    #[serde(with = "connection_id_serde")]
    pub id: ConnectionId,
    #[doc = r" Adapter capability chosen when this identity is created."]
    pub kind: ConnectionKind,
    #[doc = r" Current opaque versioned configuration reference; credentials are forbidden."]
    pub config_reference: String,
    #[doc = r" Current never-reused generation."]
    pub generation: Generation,
    #[doc = r" Current lifecycle state."]
    pub state: ConnectionState,
}

impl ConnectionRecord {
    pub(super) fn validate(&self) -> Result<(), StorageError> {
        validate_counter(self.generation.0, "connection generation")?;
        crate::api::catalogue::validate_configuration_reference(&self.config_reference)
    }
}

#[doc = r" Creation of a never-before-used connection identity."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PreparedConnection {
    #[doc = r" Active connection to create. Its generation must be non-zero."]
    pub connection: ConnectionRecord,
    #[doc = r" Optional initial application metadata committed with the identity."]
    pub configuration: Option<crate::api::catalogue::ConnectionConfiguration>,
}

impl PreparedConnection {
    #[doc = r" Validates lifecycle invariants."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input or limit errors for invalid initial connection state/generation, empty configuration references, or an initial configuration that disagrees with the connection."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.connection.generation.0 == 0 || self.connection.state != ConnectionState::Active {
            return Err(StorageError::InvalidInput(
                "a new connection must be active at a non-zero generation".to_owned(),
            ));
        }
        self.connection.validate()?;
        if let Some(configuration) = &self.configuration {
            configuration.validate_for_kind(self.connection.kind)?;
            if configuration
                .settings
                .as_ref()
                .is_some_and(crate::api::catalogue::watches_bitcoin_scripts)
            {
                return Err(StorageError::InvalidInput(
                    "configure Bitcoin wallet and address settings after registration".to_owned(),
                ));
            }
            if configuration.connection_id != self.connection.id
                || configuration.config_reference != self.connection.config_reference
            {
                return Err(StorageError::InvalidInput(
                    "initial configuration identity and reference must agree with the connection"
                        .to_owned(),
                ));
            }
        }
        Ok(())
    }
}

#[doc = r" Connection lifecycle visible to current queries."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    #[doc = r" Current work may read and mutate the connection."]
    Active,
    #[doc = r" The connection was deleted: its archive rows, movements and ownership are gone and its journals drop on the next process."]
    Deleted,
}

#[doc = r" Revision-bound keyset cursor for connection listing."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConnectionCursor {
    #[doc = r" Root identity which issued the cursor."]
    pub root_id: RootId,
    #[doc = r" Root revision represented by the listing."]
    pub data_revision: Revision,
    #[doc = r" Last returned connection identity."]
    #[serde(with = "connection_id_serde")]
    pub last_id: ConnectionId,
}

