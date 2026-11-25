#![doc = r" A plugin's authorization and credential-validation calls: begin with the plugin's license and any existing credential, poll with the opaque state, validate a file credential, and revoke a saved credential."]

use url::Url;

use super::Plugin;
use crate::authorization::{
    AuthorizationStart, AuthorizationStatus, MAX_AUTHORIZATION_URL_BYTES, MAX_POLL_STATE_BYTES,
    PollState,
};
use crate::error::{PluginError, plugin_text};
use crate::input::Credential;
use crate::license::License;
use crate::wit;

type BeginResult = (Result<wit::AuthorizationStart, String>,);
type PollResult = (Result<wit::AuthorizationStatus, String>,);
type UnitResult = (Result<(), String>,);

impl Plugin {
    #[doc = r" Starts authorizing or re-authorizing a connection, handing the plugin `license` with `now`"]
    #[doc = r" (Unix seconds) and any `existing_credential` (for link update mode / re-consent). Both"]
    #[doc = r" `license` and `existing_credential` are redacted from whatever the plugin reports."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError::InvalidOutput`] when the page is not an https URL on an approved"]
    #[doc = r" origin or the URL or poll state is too long, and otherwise [`PluginError`]."]
    pub fn begin_authorization(
        &mut self,
        license: Option<&License>,
        existing_credential: Option<&Credential>,
        now: i64,
    ) -> Result<AuthorizationStart, PluginError> {
        let (started,): BeginResult = self.run(|store, instance| {
            let params = (
                license.map(|license| wit::license(license, now)),
                existing_credential.map(Credential::lower),
            );
            self.call(store, instance, &self.exports.begin_authorization, params)
        })?;
        let mut secrets: Vec<&[u8]> = license.into_iter().flat_map(License::secrets).collect();
        if let Some(existing) = existing_credential {
            secrets.extend(existing.secrets());
        }
        let started = started.map_err(|message| self.failed(&message, &secrets))?;
        self.approved_page(&started.url, &secrets)?;
        if started.poll_state.len() > MAX_POLL_STATE_BYTES {
            return Err(self.invalid(format!(
                "the authorization poll state is longer than {MAX_POLL_STATE_BYTES} bytes"
            )));
        }
        Ok(AuthorizationStart {
            url: started.url,
            poll_state: PollState(started.poll_state),
        })
    }

    #[doc = r" Asks the plugin whether the authorization started with `poll_state` is answered. A failure"]
    #[doc = r" or denial reason has `poll_state` redacted, since it may be a bearer token."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::sync_page`] does."]
    pub fn poll_authorization(
        &mut self,
        poll_state: &PollState,
    ) -> Result<AuthorizationStatus, PluginError> {
        let (status,): PollResult = self.run(|store, instance| {
            let params = (poll_state.0.clone(),);
            self.call(store, instance, &self.exports.poll_authorization, params)
        })?;
        Ok(
            match status.map_err(|message| self.failed(&message, &[&poll_state.0]))? {
                wit::AuthorizationStatus::Pending => AuthorizationStatus::Pending,
                wit::AuthorizationStatus::Authorized(bytes) => {
                    AuthorizationStatus::Authorized(Credential::new(bytes))
                }
                wit::AuthorizationStatus::Denied(reason) => {
                    AuthorizationStatus::Denied(plugin_text(&reason, &[&poll_state.0]))
                }
            },
        )
    }

    #[doc = r" Validates a user-supplied file credential before saving it; secrets are redacted from failures."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError::Failed`] when the plugin rejects the credential, and otherwise [`PluginError`]."]
    pub fn validate_credential(
        &mut self,
        credential: &Credential,
        license: Option<&License>,
        now: i64,
    ) -> Result<(), PluginError> {
        let (validated,): UnitResult = self.run(|store, instance| {
            let params = (
                credential.lower(),
                license.map(|license| wit::license(license, now)),
            );
            self.call(store, instance, &self.exports.validate_credential, params)
        })?;
        let mut secrets: Vec<&[u8]> = credential.secrets().collect();
        secrets.extend(license.into_iter().flat_map(License::secrets));
        validated.map_err(|message| self.failed(&message, &secrets))
    }

    #[doc = r" Revokes `credential` at the server that issued it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError::Failed`] when the plugin reports the revocation failed, and otherwise [`PluginError`]."]
    pub fn revoke(&mut self, credential: &Credential) -> Result<(), PluginError> {
        let (revoked,): UnitResult = self.run(|store, instance| {
            let params = (credential.lower(),);
            self.call(store, instance, &self.exports.revoke, params)
        })?;
        let secrets: Vec<&[u8]> = credential.secrets().collect();
        revoked.map_err(|message| self.failed(&message, &secrets))
    }

    fn approved_page(&self, url: &str, secrets: &[&[u8]]) -> Result<(), PluginError> {
        if url.len() > MAX_AUTHORIZATION_URL_BYTES {
            return Err(self.invalid(format!(
                "the authorization page URL is longer than {MAX_AUTHORIZATION_URL_BYTES} bytes"
            )));
        }
        let parsed = Url::parse(url).map_err(|error| {
            self.invalid(format!("the authorization page is not a URL: {error}"))
        })?;
        if parsed.scheme() != "https" {
            return Err(self.invalid("the authorization page is not an https URL".to_owned()));
        }
        if self
            .manifest
            .origins()
            .iter()
            .any(|origin| origin.admits(&parsed))
        {
            return Ok(());
        }
        Err(self.invalid(format!(
            "the authorization page is on {}, which the manifest does not approve",
            plugin_text(&parsed.origin().ascii_serialization(), secrets)
        )))
    }

    fn invalid(&self, reason: String) -> PluginError {
        PluginError::InvalidOutput {
            plugin: self.manifest.id().clone(),
            provider: None,
            reason,
        }
    }
}
