#![doc = r" A plugin's authorization and credential-validation calls: begin with the plugin's license and any existing credential, poll with the opaque state, validate a file credential, and revoke a saved credential."]

use url::Url;

use super::{Plugin, secret_slices};
use crate::authorization::{
    AuthorizationStart, AuthorizationStatus, MAX_AUTHORIZATION_URL_BYTES, MAX_POLL_STATE_BYTES,
    PollState,
};
use crate::connection::UserEndpoint;
use crate::error::{PluginError, plugin_text, redacted};
use crate::input::Credential;
use crate::license::License;
use crate::manifest::PluginOption;
use crate::sandbox::CallControl;
use crate::wit;

type BeginResult = (Result<wit::AuthorizationStart, wit::PluginError>,);
type PollResult = (Result<wit::AuthorizationStatus, wit::PluginError>,);
type UnitResult = (Result<(), wit::PluginError>,);

impl Plugin {
    #[doc = r" Starts authorizing or re-authorizing a connection, handing the plugin `license` with `now`"]
    #[doc = r" (Unix seconds), any `existing_credential`, `endpoint`, and resolved `options`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError::InvalidOutput`] when the page is not on an approved origin or"]
    #[doc = r" configured `endpoint` or the URL or poll state is too long, and otherwise [`PluginError`]."]
    pub fn begin_authorization(
        &self,
        license: Option<&License>,
        existing_credential: Option<&Credential>,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
        now: i64,
    ) -> Result<AuthorizationStart, PluginError> {
        self.begin_authorization_with(
            license,
            existing_credential,
            endpoint,
            options,
            now,
            &CallControl::default(),
        )
    }

    #[doc = r" Like [`Self::begin_authorization`], respecting `control`'s cancellation token and deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::begin_authorization`] does, including [`PluginError::Cancelled`]."]
    pub fn begin_authorization_with(
        &self,
        license: Option<&License>,
        existing_credential: Option<&Credential>,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
        now: i64,
        control: &CallControl,
    ) -> Result<AuthorizationStart, PluginError> {
        let endpoint_fetcher = self.endpoint_fetcher(endpoint)?;
        let endpoint_str = endpoint.map(|ep| ep.as_str().to_owned());
        let lowered_options = wit::lower_options(options);
        let mut static_secrets: Vec<&[u8]> =
            license.into_iter().flat_map(License::secrets).collect();
        if let Some(existing) = existing_credential {
            static_secrets.extend(existing.secrets());
        }
        let ((started,), secrets): (BeginResult, Vec<Vec<u8>>) = self.runner.run_with_endpoint(
            endpoint_fetcher,
            control,
            &static_secrets,
            |store, instance| {
                let params = (
                    license.map(|license| wit::license(license, now)),
                    existing_credential.map(Credential::lower),
                    endpoint_str,
                    lowered_options,
                );
                self.call(store, instance, &self.exports.begin_authorization, params)
            },
        )?;
        let secret_slices = secret_slices(&secrets);
        let started = started.map_err(|error| self.plugin_error(error, &secret_slices))?;
        self.approved_page(&started.url, endpoint, &secret_slices)?;
        if started.poll_state.len() > MAX_POLL_STATE_BYTES {
            return Err(self.invalid(
                &format!(
                    "the authorization poll state is longer than {MAX_POLL_STATE_BYTES} bytes"
                ),
                &secret_slices,
            ));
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
        &self,
        poll_state: &PollState,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
    ) -> Result<AuthorizationStatus, PluginError> {
        self.poll_authorization_with(poll_state, endpoint, options, &CallControl::default())
    }

    #[doc = r" Like [`Self::poll_authorization`], respecting `control`'s cancellation token and deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::poll_authorization`] does, including [`PluginError::Cancelled`]."]
    pub fn poll_authorization_with(
        &self,
        poll_state: &PollState,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
        control: &CallControl,
    ) -> Result<AuthorizationStatus, PluginError> {
        let endpoint_fetcher = self.endpoint_fetcher(endpoint)?;
        let endpoint_str = endpoint.map(|ep| ep.as_str().to_owned());
        let lowered_options = wit::lower_options(options);
        let static_secrets = [poll_state.0.as_slice()];
        let ((status,), secrets): (PollResult, Vec<Vec<u8>>) = self.runner.run_with_endpoint(
            endpoint_fetcher,
            control,
            &static_secrets,
            |store, instance| {
                let params = (poll_state.0.clone(), endpoint_str, lowered_options);
                self.call(store, instance, &self.exports.poll_authorization, params)
            },
        )?;
        let secret_slices = secret_slices(&secrets);
        Ok(
            match status.map_err(|error| self.plugin_error(error, &secret_slices))? {
                wit::AuthorizationStatus::Pending => AuthorizationStatus::Pending,
                wit::AuthorizationStatus::Authorized(bytes) => {
                    AuthorizationStatus::Authorized(Credential::new(bytes))
                }
                wit::AuthorizationStatus::Denied(reason) => {
                    AuthorizationStatus::Denied(plugin_text(&reason, &secret_slices))
                }
            },
        )
    }

    #[doc = r" Validates a user-supplied file credential before saving it; secrets are redacted from failures."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError::Failed`] or [`PluginError::Rejected`] when the plugin rejects the credential."]
    pub fn validate_credential(
        &self,
        credential: &Credential,
        license: Option<&License>,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
        now: i64,
    ) -> Result<(), PluginError> {
        self.validate_credential_with(
            credential,
            license,
            endpoint,
            options,
            now,
            &CallControl::default(),
        )
    }

    #[doc = r" Like [`Self::validate_credential`], respecting `control`'s cancellation token and deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::validate_credential`] does, including [`PluginError::Cancelled`]."]
    pub fn validate_credential_with(
        &self,
        credential: &Credential,
        license: Option<&License>,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
        now: i64,
        control: &CallControl,
    ) -> Result<(), PluginError> {
        let endpoint_fetcher = self.endpoint_fetcher(endpoint)?;
        let endpoint_str = endpoint.map(|ep| ep.as_str().to_owned());
        let lowered_options = wit::lower_options(options);
        let mut static_secrets: Vec<&[u8]> = credential.secrets().collect();
        static_secrets.extend(license.into_iter().flat_map(License::secrets));
        let ((validated,), secrets): (UnitResult, Vec<Vec<u8>>) = self.runner.run_with_endpoint(
            endpoint_fetcher,
            control,
            &static_secrets,
            |store, instance| {
                let params = (
                    credential.lower(),
                    license.map(|license| wit::license(license, now)),
                    endpoint_str,
                    lowered_options,
                );
                self.call(store, instance, &self.exports.validate_credential, params)
            },
        )?;
        let secret_slices = secret_slices(&secrets);
        validated.map_err(|error| self.plugin_error(error, &secret_slices))
    }

    #[doc = r" Revokes `credential` at the server that issued it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError::Failed`] when the plugin reports the revocation failed, and otherwise [`PluginError`]."]
    pub fn revoke(
        &self,
        credential: &Credential,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
    ) -> Result<(), PluginError> {
        self.revoke_with(credential, endpoint, options, &CallControl::default())
    }

    #[doc = r" Like [`Self::revoke`], respecting `control`'s cancellation token and deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::revoke`] does, including [`PluginError::Cancelled`]."]
    pub fn revoke_with(
        &self,
        credential: &Credential,
        endpoint: Option<&UserEndpoint>,
        options: &[PluginOption],
        control: &CallControl,
    ) -> Result<(), PluginError> {
        let endpoint_fetcher = self.endpoint_fetcher(endpoint)?;
        let endpoint_str = endpoint.map(|ep| ep.as_str().to_owned());
        let lowered_options = wit::lower_options(options);
        let static_secrets: Vec<&[u8]> = credential.secrets().collect();
        let ((revoked,), secrets): (UnitResult, Vec<Vec<u8>>) = self.runner.run_with_endpoint(
            endpoint_fetcher,
            control,
            &static_secrets,
            |store, instance| {
                let params = (credential.lower(), endpoint_str, lowered_options);
                self.call(store, instance, &self.exports.revoke, params)
            },
        )?;
        let secret_slices = secret_slices(&secrets);
        revoked.map_err(|error| self.plugin_error(error, &secret_slices))
    }

    fn approved_page(
        &self,
        url: &str,
        endpoint: Option<&UserEndpoint>,
        secrets: &[&[u8]],
    ) -> Result<(), PluginError> {
        if url.len() > MAX_AUTHORIZATION_URL_BYTES {
            return Err(self.invalid(
                &format!(
                    "the authorization page URL is longer than {MAX_AUTHORIZATION_URL_BYTES} bytes"
                ),
                secrets,
            ));
        }
        let parsed = Url::parse(url).map_err(|error| {
            self.invalid(
                &format!("the authorization page is not a URL: {error}"),
                secrets,
            )
        })?;
        if let Some(user_endpoint) = endpoint
            && parsed.scheme() == user_endpoint.url().scheme()
            && parsed.origin() == user_endpoint.url().origin()
        {
            return Ok(());
        }
        if parsed.scheme() != "https" {
            return Err(self.invalid("the authorization page is not an https URL", secrets));
        }
        if self
            .manifest
            .origins()
            .iter()
            .any(|origin| origin.admits(&parsed))
        {
            return Ok(());
        }
        Err(self.invalid(
            &format!(
                "the authorization page is on {}, which the manifest does not approve",
                plugin_text(&parsed.origin().ascii_serialization(), secrets)
            ),
            secrets,
        ))
    }

    fn invalid(&self, reason: &str, secrets: &[&[u8]]) -> PluginError {
        PluginError::InvalidOutput {
            plugin: self.manifest.id().clone(),
            provider: None,
            reason: redacted(reason, secrets),
        }
    }
}
