#![doc = r" Authorizes a plugin connection through its plugin, polling until the user answers and saving the issued credential, and revokes that credential."]

use std::thread;
use std::time::{Duration, Instant};

use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use clams_plugin_host::{AccountKey, AuthorizationStatus, Credential, PollState};

use super::credential::{PluginConnectionError, printable};
use crate::Engine;
use crate::plugins::{InstalledPlugins, PluginStoreError};

#[doc = r" Most bytes of a Clams account key."]
pub const MAX_ACCOUNT_KEY_BYTES: usize = 4 * 1024;
#[doc = r" How long an authorization waits between polls of its plugin."]
pub const AUTHORIZATION_POLL_INTERVAL: Duration = Duration::from_secs(2);

#[doc = r" Why authorizing or revoking a plugin connection failed. Messages never contain the account key"]
#[doc = r" or the connection's credential."]
#[derive(Debug, thiserror::Error)]
pub enum PluginAuthorizationError {
    #[doc = r" The connection is missing, inactive or not a plugin connection, or storage failed."]
    #[error(transparent)]
    Connection(#[from] PluginConnectionError),
    #[doc = r" The account key is empty, too long or not printable text."]
    #[error(
        "the account key must be 1 to {MAX_ACCOUNT_KEY_BYTES} bytes of printable ASCII text; check the key file"
    )]
    InvalidAccountKey,
    #[doc = r" The connection's plugin is not installed or could not be loaded."]
    #[error(transparent)]
    Plugin(#[from] PluginStoreError),
    #[doc = r" The plugin failed, broke the sandbox or returned an invalid answer; secrets are redacted."]
    #[error("{0}")]
    Failed(String),
    #[doc = r" The user denied the authorization or the account server refused it."]
    #[error("plugin {plugin} reports the authorization was denied: {reason}")]
    Denied {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's printable, bounded reason."]
        reason: String,
    },
    #[doc = r" The user did not answer before the deadline; nothing was saved."]
    #[error("the authorization was not approved before the deadline; nothing was saved")]
    TimedOut,
}

#[doc = r" An authorization the plugin started: the page the user approves it on, kept until it is answered."]
#[derive(Debug)]
pub struct PendingAuthorization {
    connection_id: ConnectionId,
    label: String,
    plugin: PluginId,
    page: String,
    poll_state: PollState,
}

impl PendingAuthorization {
    #[doc = r" The https page on one of the plugin's approved origins where the user approves the connection."]
    #[must_use]
    pub fn page(&self) -> &str {
        &self.page
    }

    #[doc = r" The connection's label."]
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

#[doc = r" What revoking a plugin connection's credential did."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Revocation {
    #[doc = r" No credential was saved, so nothing was revoked or changed."]
    NotAuthorized,
    #[doc = r" The server revoked the saved credential."]
    Revoked,
}

impl Engine {
    #[doc = r" The plugin the active plugin connection `connection_id` syncs through."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginConnectionError`] for a missing, inactive or non-plugin connection."]
    pub fn connection_plugin_id(
        &self,
        connection_id: ConnectionId,
    ) -> Result<PluginId, PluginConnectionError> {
        Ok(self.plugin_connection(connection_id)?.plugin)
    }

    #[doc = r" Starts authorizing the plugin connection `connection_id`. With `Some(account_key)`, the"]
    #[doc = r" user's Clams account key, trimmed of surrounding whitespace, goes to the plugin and is never"]
    #[doc = r" stored; with `None` the plugin receives an empty key. Callers pass the key only to plugins"]
    #[doc = r" installed from the Clams plugin registry. A connection that already has a saved credential"]
    #[doc = r" is deauthorized first, so its old authorization is revoked at the plugin's server and stops"]
    #[doc = r" counting toward the account before the new one starts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError`] for an invalid key, a missing, inactive or non-plugin"]
    #[doc = r" connection, an uninstalled plugin, a revocation of the saved credential that failed, which"]
    #[doc = r" keeps it saved, or a plugin failure such as a page off its approved origins."]
    pub fn begin_plugin_authorization(
        &mut self,
        connection_id: ConnectionId,
        account_key: Option<&[u8]>,
        plugins: &mut InstalledPlugins,
    ) -> Result<PendingAuthorization, PluginAuthorizationError> {
        let key = match account_key {
            Some(key) => printable(key, MAX_ACCOUNT_KEY_BYTES)
                .ok_or(PluginAuthorizationError::InvalidAccountKey)?,
            None => Vec::new(),
        };
        self.deauthorize_plugin_connection(connection_id, plugins)?;
        let connection = self.plugin_connection(connection_id)?;
        let started = plugins
            .plugin(&connection.plugin)?
            .begin_authorization(&AccountKey::new(key))
            .map_err(|error| PluginAuthorizationError::Failed(error.to_string()))?;
        Ok(PendingAuthorization {
            connection_id,
            label: connection.label,
            plugin: connection.plugin,
            page: started.url,
            poll_state: started.poll_state,
        })
    }

    #[doc = r" Polls `pending` every [`AUTHORIZATION_POLL_INTERVAL`] until the user answers or `deadline`"]
    #[doc = r" passes, and saves the credential an approval issues as the connection's credential."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError::Denied`], [`PluginAuthorizationError::TimedOut`], a plugin"]
    #[doc = r" failure, or an invalid credential or storage failure; nothing is written on error."]
    pub fn finish_plugin_authorization(
        &mut self,
        pending: &PendingAuthorization,
        plugins: &mut InstalledPlugins,
        deadline: Instant,
    ) -> Result<(), PluginAuthorizationError> {
        let plugin = plugins.plugin(&pending.plugin)?;
        loop {
            let status = plugin
                .poll_authorization(&pending.poll_state)
                .map_err(|error| PluginAuthorizationError::Failed(error.to_string()))?;
            match status {
                AuthorizationStatus::Pending => {}
                AuthorizationStatus::Authorized(credential) => {
                    let credential = credential.into_bytes();
                    return Ok(self.save_plugin_credential(pending.connection_id, &credential)?);
                }
                AuthorizationStatus::Denied(reason) => {
                    return Err(PluginAuthorizationError::Denied {
                        plugin: pending.plugin.clone(),
                        reason,
                    });
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(PluginAuthorizationError::TimedOut);
            }
            thread::sleep(remaining.min(AUTHORIZATION_POLL_INTERVAL));
        }
    }

    #[doc = r" Asks the server to revoke the plugin connection's saved credential, keeping it saved."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError`] for a missing, inactive or non-plugin connection, an"]
    #[doc = r" uninstalled plugin, or a revocation the plugin reports failed."]
    pub fn revoke_plugin_credential(
        &self,
        connection_id: ConnectionId,
        plugins: &mut InstalledPlugins,
    ) -> Result<Revocation, PluginAuthorizationError> {
        let connection = self.plugin_connection(connection_id)?;
        let Some(credential) = connection.credential else {
            return Ok(Revocation::NotAuthorized);
        };
        plugins
            .plugin(&connection.plugin)?
            .revoke(&Credential::new(credential))
            .map_err(|error| PluginAuthorizationError::Failed(error.to_string()))?;
        Ok(Revocation::Revoked)
    }

    #[doc = r" Revokes the plugin connection's saved credential, then clears it in one commit that keeps"]
    #[doc = r" every record and journal. A connection without a saved credential is left unchanged."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors of [`Self::revoke_plugin_credential`], or a storage failure; when the"]
    #[doc = r" revocation fails the credential stays saved."]
    pub fn deauthorize_plugin_connection(
        &mut self,
        connection_id: ConnectionId,
        plugins: &mut InstalledPlugins,
    ) -> Result<Revocation, PluginAuthorizationError> {
        let revocation = self.revoke_plugin_credential(connection_id, plugins)?;
        if revocation == Revocation::Revoked {
            let connection = self.plugin_connection(connection_id)?;
            self.write_plugin_credential(&connection, None)?;
        }
        Ok(revocation)
    }
}
