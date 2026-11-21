#![doc = r" Authorizes a plugin connection through its plugin, polling until the user answers and saving the issued credential, and revokes that credential."]

use std::thread;
use std::time::{Duration, Instant, SystemTime};

use clams_journal::plugin::PluginId;
use clams_ledger::{ConnectionId, DateTime, Utc};
use clams_plugin_host::{AuthorizationStatus, Credential, PollState};

use super::credential::PluginConnectionError;
use crate::Engine;
use crate::plugins::{InstalledPlugins, PluginStoreError};

#[doc = r" How long an authorization waits between polls of its plugin."]
pub const AUTHORIZATION_POLL_INTERVAL: Duration = Duration::from_secs(2);

#[doc = r" Why authorizing or revoking a plugin connection failed. Messages never contain the license"]
#[doc = r" or the connection's credential."]
#[derive(Debug, thiserror::Error)]
pub enum PluginAuthorizationError {
    #[doc = r" The connection is missing, inactive or not a plugin connection, or storage failed."]
    #[error(transparent)]
    Connection(#[from] PluginConnectionError),
    #[doc = r" The connection's plugin is not installed, could not be loaded, or needs a license that is"]
    #[doc = r" not stored."]
    #[error(transparent)]
    Plugin(#[from] PluginStoreError),
    #[doc = r" The connector expects the other credential setup method."]
    #[error("plugin {plugin} requires {method}")]
    CredentialMethod {
        #[doc = r" The installed connector."]
        plugin: PluginId,
        #[doc = r" The setup command to run."]
        method: &'static str,
    },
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
    #[doc = r" A user-supplied credential can be removed locally. Its provider manages revocation."]
    ProviderManaged,
}

impl Engine {
    #[doc = r" Starts authorizing the plugin connection `connection_id`. A plugin whose manifest declares"]
    #[doc = r" `[license]` receives its stored license; without one stored nothing is called or changed."]
    #[doc = r" A connection that already has a saved credential is deauthorized first, so its old"]
    #[doc = r" authorization is revoked at the plugin's server before the new one starts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError`] for a missing, inactive or non-plugin connection, an"]
    #[doc = r" uninstalled plugin, a license that is not stored, a revocation of the saved credential that"]
    #[doc = r" failed, which keeps it saved, or a plugin failure such as a page off its approved origins."]
    pub fn begin_plugin_authorization(
        &mut self,
        connection_id: ConnectionId,
        plugins: &mut InstalledPlugins,
    ) -> Result<PendingAuthorization, PluginAuthorizationError> {
        let plugin = self.plugin_connection(connection_id)?.plugin;
        let (loaded, license) = plugins.licensed(&plugin)?;
        if loaded.manifest().credential_file() {
            return Err(PluginAuthorizationError::CredentialMethod {
                plugin,
                method: "connection authorize --connection UUID_OR_LABEL --credential-file FILE",
            });
        }
        self.deauthorize_plugin_connection(connection_id, plugins)?;
        let connection = self.plugin_connection(connection_id)?;
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
        let started = plugins
            .plugin(&connection.plugin)?
            .begin_authorization(license.as_ref(), now)
            .map_err(|error| PluginAuthorizationError::Failed(error.to_string()))?;
        Ok(PendingAuthorization {
            connection_id,
            label: connection.label,
            plugin: connection.plugin,
            page: started.url,
            poll_state: started.poll_state,
        })
    }

    #[doc = r" Saves a supplied read-only API credential for a connector that declares file authorization."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a missing or invalid connector, a browser-authorized connector, an invalid"]
    #[doc = r" credential or a storage failure. Nothing is changed on failure."]
    pub fn authorize_plugin_from_file(
        &mut self,
        connection_id: ConnectionId,
        plugins: &mut InstalledPlugins,
        credential: &[u8],
    ) -> Result<(), PluginAuthorizationError> {
        let plugin = self.plugin_connection(connection_id)?.plugin;
        if !plugins.plugin(&plugin)?.manifest().credential_file() {
            return Err(PluginAuthorizationError::CredentialMethod {
                plugin,
                method: "browser authorization via connection authorize without --credential-file",
            });
        }
        Ok(self.save_plugin_credential(connection_id, credential)?)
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

    #[doc = r" Asks the server to revoke a browser-issued credential. A file credential remains provider-managed."]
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
        let plugin = plugins.plugin(&connection.plugin)?;
        if plugin.manifest().credential_file() {
            return Ok(Revocation::ProviderManaged);
        }
        plugin
            .revoke(&Credential::new(credential))
            .map_err(|error| PluginAuthorizationError::Failed(error.to_string()))?;
        Ok(Revocation::Revoked)
    }

    #[doc = r" Revokes a browser-issued credential and clears any saved credential in one commit that keeps"]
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
        if revocation != Revocation::NotAuthorized {
            let connection = self.plugin_connection(connection_id)?;
            self.write_plugin_credential(&connection, None)?;
        }
        Ok(revocation)
    }
}
