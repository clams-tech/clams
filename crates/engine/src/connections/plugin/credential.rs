#![doc = r" A plugin connection's saved credential: read with the connection's plugin, saved after authorization and cleared, never echoed."]

use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{
    ConnectionConfiguration, ConnectionSettings, PluginConnectionConfiguration,
};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, StorageError};
use clams_storage_sqlite::{ConnectionMaterial, ConnectionMaterialBinding};

use crate::Engine;

#[doc = r" Most bytes of a plugin connection's credential."]
pub const MAX_PLUGIN_SECRET_BYTES: usize = 16 * 1024;

#[doc = r" Why a plugin connection's credential could not be read or saved. Messages never contain it."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum PluginConnectionError {
    #[doc = r" The connection does not exist."]
    #[error("connection does not exist")]
    MissingConnection,
    #[doc = r" The connection is not a plugin connection."]
    #[error("connection is not a plugin connection; only plugin connections are authorized")]
    WrongConnectionKind,
    #[doc = r" The connection is being deleted."]
    #[error("connection is not active")]
    InactiveConnection,
    #[doc = r" The credential is empty, too long, or not printable text."]
    #[error(
        "the authorized credential must be 1 to {MAX_PLUGIN_SECRET_BYTES} bytes of printable ASCII text; report this to the plugin's publisher"
    )]
    InvalidSecret,
    #[doc = r" The credential could not be read or stored."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[doc = r" An active plugin connection: its configuration and settings, its plugin, its credential and"]
#[doc = r" CA if saved, and the binding new material is saved under."]
pub(crate) struct PluginConnection {
    pub(crate) configuration: ConnectionConfiguration,
    pub(crate) settings: PluginConnectionConfiguration,
    pub(crate) plugin: PluginId,
    pub(crate) credential: Option<Vec<u8>>,
    pub(crate) ca: Option<Vec<u8>>,
    pub(crate) binding: ConnectionMaterialBinding,
}

#[doc = r" The private material of a plugin connection: its credential and its endpoint's CA."]
pub(crate) fn plugin_material(
    binding: ConnectionMaterialBinding,
    credential: Option<Vec<u8>>,
    ca: Option<Vec<u8>>,
) -> ConnectionMaterial {
    ConnectionMaterial {
        binding,
        rune: None,
        macaroon: None,
        lnc_pairing: None,
        client_secret: None,
        password: None,
        ca,
        rpc_cookie: None,
        liquid_viewing: None,
        plugin_secret: credential,
    }
}

#[doc = r" `bytes` trimmed of surrounding whitespace when 1 to `maximum` bytes of single-token graphic ASCII remain."]
pub(crate) fn printable(bytes: &[u8], maximum: usize) -> Option<Vec<u8>> {
    let trimmed = bytes.trim_ascii();
    let printable = trimmed.iter().all(u8::is_ascii_graphic);
    (!trimmed.is_empty() && trimmed.len() <= maximum && printable).then(|| trimmed.to_vec())
}

#[doc = r" `bytes` trimmed of surrounding whitespace when 1 to `maximum` bytes of printable ASCII"]
#[doc = r" (including spaces, tabs and line breaks for JSON or PEM credentials) remain."]
pub(crate) fn printable_credential(bytes: &[u8], maximum: usize) -> Option<Vec<u8>> {
    let trimmed = bytes.trim_ascii();
    let valid = trimmed
        .iter()
        .all(|byte| byte.is_ascii_graphic() || matches!(byte, b' ' | b'\t' | b'\n' | b'\r'));
    (!trimmed.is_empty() && trimmed.len() <= maximum && valid).then(|| trimmed.to_vec())
}

impl Engine {
    #[doc = r" Reads the active plugin connection `connection_id` with its saved credential."]
    pub(crate) fn plugin_connection(
        &self,
        connection_id: ConnectionId,
    ) -> Result<PluginConnection, PluginConnectionError> {
        let read = self.read()?;
        let descriptor = read
            .connection_descriptor(connection_id)?
            .ok_or(PluginConnectionError::MissingConnection)?;
        if descriptor.connection.kind != ConnectionKind::Plugin {
            return Err(PluginConnectionError::WrongConnectionKind);
        }
        if descriptor.connection.state != ConnectionState::Active {
            return Err(PluginConnectionError::InactiveConnection);
        }
        let record = descriptor
            .configuration
            .ok_or(PluginConnectionError::MissingConnection)?;
        let Some(ConnectionSettings::Plugin(settings)) = record.configuration.settings.clone()
        else {
            return Err(PluginConnectionError::WrongConnectionKind);
        };
        let plugin = read
            .view()
            .connection_plugin(connection_id)?
            .ok_or(PluginConnectionError::WrongConnectionKind)?;
        let material = read.view().connection_material(connection_id)?;
        let (credential, ca) = material.map_or((None, None), |material| {
            (material.plugin_secret, material.ca)
        });
        Ok(PluginConnection {
            configuration: record.configuration,
            settings,
            plugin,
            credential,
            ca,
            binding: ConnectionMaterialBinding {
                connection_id,
                generation: descriptor.connection.generation,
                configuration_revision: record.revision,
                source: None,
            },
        })
    }

    #[doc = r" Whether the active plugin connection `connection_id` has a saved credential."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginConnectionError`] for a missing, inactive or non-plugin connection, or a"]
    #[doc = r" storage failure."]
    pub fn plugin_credential_saved(
        &self,
        connection_id: ConnectionId,
    ) -> Result<bool, PluginConnectionError> {
        Ok(self.plugin_connection(connection_id)?.credential.is_some())
    }

    #[doc = r" Replaces the saved credential of `connection` with `credential`, or clears it, in one"]
    #[doc = r" commit that keeps its CA and every record and journal."]
    pub(crate) fn write_plugin_credential(
        &mut self,
        connection: &PluginConnection,
        credential: Option<Vec<u8>>,
    ) -> Result<(), PluginConnectionError> {
        let material = plugin_material(
            connection.binding.clone(),
            credential,
            connection.ca.clone(),
        );
        Ok(self
            .store
            .replace_connection_materials(std::slice::from_ref(&material))?)
    }

    #[doc = r" Saves `credential`, trimmed of surrounding whitespace, as the plugin connection's"]
    #[doc = r" credential in one commit. The plugin receives it on every sync page and revocation; nothing"]
    #[doc = r" else reads it, and backups leave it out unless asked."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginConnectionError`] for a missing, inactive or non-plugin connection, an"]
    #[doc = r" invalid credential, or a storage failure; nothing is written on error."]
    pub fn save_plugin_credential(
        &mut self,
        connection_id: ConnectionId,
        credential: &[u8],
    ) -> Result<(), PluginConnectionError> {
        let credential = printable_credential(credential, MAX_PLUGIN_SECRET_BYTES)
            .ok_or(PluginConnectionError::InvalidSecret)?;
        let connection = self.plugin_connection(connection_id)?;
        self.write_plugin_credential(&connection, Some(credential))
    }
}
