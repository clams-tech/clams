#![doc = "Non-secret presence summary of saved connection credentials and CA material."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::{ConnectionKind, StorageError};

use crate::EngineRead;

#[doc = "Whether a connection currently has saved credentials, CA or RPC cookie material, without exposing any bytes."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConnectionMaterialPresence {
    #[doc = "Whether the connection's primary credential is saved, or `None` when this kind uses no connection credential."]
    pub credential_saved: Option<bool>,
    #[doc = "Whether a custom TLS CA certificate is saved for this connection."]
    pub ca_saved: bool,
    #[doc = "Whether a Bitcoin Core RPC cookie is saved for this connection's onchain source."]
    pub rpc_cookie_saved: bool,
}

impl EngineRead<'_> {
    #[doc = "Reports non-secret credential and CA presence for `connection_id` without exposing secret bytes."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error if connection material metadata cannot be read."]
    pub fn connection_material_presence(
        &self,
        connection_id: ConnectionId,
        kind: ConnectionKind,
    ) -> Result<ConnectionMaterialPresence, StorageError> {
        let saved = self.view().connection_material(connection_id)?;
        let credential_saved = match kind {
            ConnectionKind::CoreLn => Some(saved.as_ref().is_some_and(|row| row.rune.is_some())),
            ConnectionKind::Lnd => Some(
                saved
                    .as_ref()
                    .is_some_and(|row| row.macaroon.is_some() || row.lnc_pairing.is_some()),
            ),
            ConnectionKind::Nwc => Some(
                saved
                    .as_ref()
                    .is_some_and(|row| row.client_secret.is_some()),
            ),
            ConnectionKind::Phoenixd => {
                Some(saved.as_ref().is_some_and(|row| row.password.is_some()))
            }
            ConnectionKind::LiquidDescriptor => Some(
                saved
                    .as_ref()
                    .is_some_and(|row| row.liquid_viewing.is_some()),
            ),
            ConnectionKind::Plugin => Some(
                saved
                    .as_ref()
                    .is_some_and(|row| row.plugin_secret.is_some()),
            ),
            ConnectionKind::Address
            | ConnectionKind::XPub
            | ConnectionKind::Descriptor
            | ConnectionKind::Custom
            | ConnectionKind::Phoenix
            | ConnectionKind::River
            | _ => None,
        };
        Ok(ConnectionMaterialPresence {
            credential_saved,
            ca_saved: saved.as_ref().is_some_and(|row| row.ca.is_some()),
            rpc_cookie_saved: saved.as_ref().is_some_and(|row| row.rpc_cookie.is_some()),
        })
    }

    #[doc = "Returns the plugin ID registered for a plugin connection, if any."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a storage error if the plugin binding cannot be read."]
    pub fn connection_plugin_id(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<String>, StorageError> {
        Ok(self
            .view()
            .connection_plugin(connection_id)?
            .map(|plugin| plugin.as_str().to_owned()))
    }
}
