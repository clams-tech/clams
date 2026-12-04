#![doc = r" Authorizes a plugin connection through its plugin, polling until the user answers and saving the issued credential, and revokes that credential."]

use std::thread;
use std::time::{Duration, Instant};

use clams_journal::plugin::PluginId;
use clams_ledger::{ConnectionId, Timestamp};
use clams_plugin_host::{AuthorizationStatus, Credential, PluginError, PollState};

use super::credential::PluginConnectionError;
use super::settings::PluginSetupError;
use crate::Engine;
use crate::plugins::{InstalledPlugins, PluginStoreError};

#[doc = r" How long an authorization waits between polls of its plugin."]
pub const AUTHORIZATION_POLL_INTERVAL: Duration = Duration::from_secs(2);
#[doc = r" Sleep slice while waiting between authorization polls so cancellation stops promptly."]
const AUTHORIZATION_CANCEL_SLICE: Duration = Duration::from_millis(100);

#[doc = r" Why authorizing or revoking a plugin connection failed. Messages never contain the license"]
#[doc = r" or the connection's credential."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum PluginAuthorizationError {
    #[doc = r" The connection is missing, inactive or not a plugin connection, or storage failed."]
    #[error(transparent)]
    Connection(#[from] PluginConnectionError),
    #[doc = r" The connection's plugin is not installed, could not be loaded, or needs a license that is"]
    #[doc = r" not stored."]
    #[error(transparent)]
    Plugin(#[from] PluginStoreError),
    #[doc = r" The connection's endpoint, CA or options no longer suit its plugin's manifest."]
    #[error(transparent)]
    Settings(Box<PluginSetupError>),
    #[doc = r" The connector expects the other credential setup method."]
    #[error("plugin {plugin} requires {method}")]
    CredentialMethod {
        #[doc = r" The installed connector."]
        plugin: PluginId,
        #[doc = r" The setup command to run."]
        method: &'static str,
    },
    #[doc = r" The plugin failed, broke the sandbox or returned an invalid answer; secrets are redacted."]
    #[error(transparent)]
    Failed(#[from] PluginError),
    #[doc = r" The user denied the authorization or the account server refused it."]
    #[error("plugin {plugin} reports the authorization was denied: {reason}")]
    Denied {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's printable, bounded reason."]
        reason: String,
    },
    #[doc = r" The authorization was cancelled before the user answered; nothing was saved."]
    #[error("the authorization was cancelled; nothing was saved")]
    Cancelled,
    #[doc = r" The user did not answer before the deadline; nothing was saved."]
    #[error("the authorization was not approved before the deadline; nothing was saved")]
    TimedOut,
}

impl From<PluginSetupError> for PluginAuthorizationError {
    fn from(error: PluginSetupError) -> Self {
        Self::Settings(Box::new(error))
    }
}

#[doc = r" An authorization the plugin started: the page the user approves it on, kept until it is answered."]
#[derive(Debug)]
pub struct PendingAuthorization {
    connection_id: ConnectionId,
    label: String,
    plugin: PluginId,
    page: String,
    poll_state: PollState,
    previous_credential: Option<Credential>,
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

#[doc = r" What happened to the previous saved credential after a replacement authorization succeeded."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PreviousRevocation {
    #[doc = r" No previous credential existed, or the provider returned the same credential."]
    NotNeeded,
    #[doc = r" The previous credential was revoked at the server after saving the new one."]
    Revoked,
    #[doc = r" The new credential is saved, but revoking the previous credential failed with this reason."]
    Failed(String),
}

#[doc = r" Outcome of a completed browser authorization."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthorizationOutcome {
    #[doc = r" Whether an earlier saved credential was revoked after the replacement was persisted."]
    pub previous_revocation: PreviousRevocation,
}

#[doc = r" What revoking a plugin connection's credential did."]
#[non_exhaustive]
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
    #[doc = r" Any already-saved credential is kept intact until the replacement authorization succeeds,"]
    #[doc = r" so a failed, denied or timed-out re-authorization never strands a working connection."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError`] for a missing, inactive or non-plugin connection, an"]
    #[doc = r" uninstalled plugin, a license that is not stored, or a plugin failure such as a page off"]
    #[doc = r" its approved origins."]
    pub fn begin_plugin_authorization(
        &mut self,
        connection_id: ConnectionId,
        plugins: &mut InstalledPlugins,
        now: Timestamp,
    ) -> Result<PendingAuthorization, PluginAuthorizationError> {
        let connection = self.plugin_connection(connection_id)?;
        let (loaded, license) = plugins.licensed(&connection.plugin)?;
        let (input, endpoint) = connection.admit(loaded)?;
        if loaded.manifest().credential_file() {
            return Err(PluginAuthorizationError::CredentialMethod {
                plugin: connection.plugin,
                method: "credential-file authorization",
            });
        }
        let existing = connection.credential.map(Credential::new);
        let started = loaded.begin_authorization(
            license.as_ref(),
            existing.as_ref(),
            endpoint.as_ref(),
            &input.options,
            now.timestamp(),
        )?;
        Ok(PendingAuthorization {
            connection_id,
            label: connection.configuration.label,
            plugin: connection.plugin,
            page: started.url,
            poll_state: started.poll_state,
            previous_credential: existing,
        })
    }

    #[doc = r" Validates and saves a supplied read-only API credential for a connector that declares file authorization."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a missing or invalid connector, a browser-authorized connector, an invalid"]
    #[doc = r" credential, a failed plugin validation check or a storage failure. Nothing is changed on failure."]
    pub fn authorize_plugin_from_file(
        &mut self,
        connection_id: ConnectionId,
        plugins: &mut InstalledPlugins,
        credential: &[u8],
        now: Timestamp,
    ) -> Result<(), PluginAuthorizationError> {
        let connection = self.plugin_connection(connection_id)?;
        let (loaded, license) = plugins.licensed(&connection.plugin)?;
        let (input, endpoint) = connection.admit(loaded)?;
        if !loaded.manifest().credential_file() {
            return Err(PluginAuthorizationError::CredentialMethod {
                plugin: connection.plugin,
                method: "interactive browser authorization",
            });
        }
        let cleaned = super::credential::printable_credential(
            credential,
            super::credential::MAX_PLUGIN_SECRET_BYTES,
        )
        .ok_or(PluginConnectionError::InvalidSecret)?;
        loaded.validate_credential(
            &Credential::new(cleaned.clone()),
            license.as_ref(),
            endpoint.as_ref(),
            &input.options,
            now.timestamp(),
        )?;
        Ok(self.save_plugin_credential(connection_id, &cleaned)?)
    }

    #[doc = r" Polls `pending` once and, when approved, saves the credential and revokes any different"]
    #[doc = r" previous credential. Returns `Ok(None)` while still pending, so UI callers can drive their"]
    #[doc = r" own timer and cancellation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError::Denied`], a plugin failure, or a storage failure."]
    pub fn poll_plugin_authorization(
        &mut self,
        pending: &PendingAuthorization,
        plugins: &mut InstalledPlugins,
    ) -> Result<Option<AuthorizationOutcome>, PluginAuthorizationError> {
        let plugin = plugins.plugin(&pending.plugin)?;
        let (input, endpoint) = self
            .plugin_connection(pending.connection_id)?
            .admit(plugin)?;
        let status =
            plugin.poll_authorization(&pending.poll_state, endpoint.as_ref(), &input.options)?;
        match status {
            AuthorizationStatus::Pending => Ok(None),
            AuthorizationStatus::Authorized(credential) => {
                let bytes = credential.into_bytes();
                self.save_plugin_credential(pending.connection_id, &bytes)?;
                let previous_revocation = match pending.previous_credential.as_ref() {
                    Some(previous) if previous.clone().into_bytes() != bytes => {
                        match plugin.revoke(previous, endpoint.as_ref(), &input.options) {
                            Ok(()) => PreviousRevocation::Revoked,
                            Err(error) => PreviousRevocation::Failed(error.to_string()),
                        }
                    }
                    Some(_) | None => PreviousRevocation::NotNeeded,
                };
                Ok(Some(AuthorizationOutcome {
                    previous_revocation,
                }))
            }
            AuthorizationStatus::Denied(reason) => Err(PluginAuthorizationError::Denied {
                plugin: pending.plugin.clone(),
                reason,
            }),
            _ => Err(PluginAuthorizationError::Denied {
                plugin: pending.plugin.clone(),
                reason: "unsupported authorization status".to_owned(),
            }),
        }
    }

    #[doc = r" Polls `pending` every [`AUTHORIZATION_POLL_INTERVAL`] until the user answers or `deadline`"]
    #[doc = r" passes, saves the issued credential, and revokes any different previous credential."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError::Denied`], [`PluginAuthorizationError::TimedOut`], a plugin"]
    #[doc = r" failure, or an invalid credential or storage failure; nothing is written on error."]
    pub fn finish_plugin_authorization(
        &mut self,
        pending: &PendingAuthorization,
        plugins: &mut InstalledPlugins,
        deadline: Instant,
    ) -> Result<AuthorizationOutcome, PluginAuthorizationError> {
        self.finish_plugin_authorization_cancellable(
            pending,
            plugins,
            deadline,
            &crate::CancellationToken::default(),
        )
    }

    #[doc = r" Like [`Self::finish_plugin_authorization`], stopping promptly when `cancellation` fires."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginAuthorizationError::Cancelled`] on cancellation, or the errors of"]
    #[doc = r" [`Self::finish_plugin_authorization`]."]
    pub fn finish_plugin_authorization_cancellable(
        &mut self,
        pending: &PendingAuthorization,
        plugins: &mut InstalledPlugins,
        deadline: Instant,
        cancellation: &crate::CancellationToken,
    ) -> Result<AuthorizationOutcome, PluginAuthorizationError> {
        loop {
            if cancellation.is_cancelled() {
                return Err(PluginAuthorizationError::Cancelled);
            }
            if let Some(outcome) = self.poll_plugin_authorization(pending, plugins)? {
                return Ok(outcome);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(PluginAuthorizationError::TimedOut);
            }
            let wake = Instant::now()
                .checked_add(remaining.min(AUTHORIZATION_POLL_INTERVAL))
                .unwrap_or(deadline);
            while Instant::now() < wake {
                if cancellation.is_cancelled() {
                    return Err(PluginAuthorizationError::Cancelled);
                }
                let step = wake.saturating_duration_since(Instant::now());
                thread::sleep(step.min(AUTHORIZATION_CANCEL_SLICE));
            }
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
        let (input, endpoint) =
            super::settings::admit(plugin, &connection.settings, connection.ca.as_deref())?;
        plugin.revoke(
            &Credential::new(credential),
            endpoint.as_ref(),
            &input.options,
        )?;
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
