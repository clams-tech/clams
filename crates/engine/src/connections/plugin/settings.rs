#![doc = r" A plugin connection's endpoint, CA and options: checked against its connector's manifest, and admitted into the loaded plugin before each call."]

use std::collections::BTreeMap;

use clams_http::{Tls, Trust};
use clams_plugin_host::{ConnectorInput, ConnectorSettingsError, Manifest, Plugin, UserEndpoint};
use clams_storage_sqlite::api::catalogue::PluginConnectionConfiguration;
use clams_storage_sqlite::api::{ConnectionKind, StorageError};

use super::credential::{PluginConnection, PluginConnectionError};
use crate::connections::{ConnectionRegistrationError, CredentialFile};
use crate::plugins::PluginStoreError;

#[doc = r" What the user gives a plugin connection: the endpoint its connector syncs from, the PEM CA"]
#[doc = r" that endpoint's server needs, and `NAME=VALUE` choices of the connector's declared options."]
#[non_exhaustive]
#[derive(Clone, Default)]
pub struct PluginSetup {
    #[doc = r" The endpoint, required exactly when the manifest sets `user_endpoint = true`."]
    pub endpoint: Option<String>,
    #[doc = r" The option choices, each `NAME=VALUE`; omitted options take their declared defaults."]
    pub options: Vec<String>,
    #[doc = r" Additional PEM roots for the endpoint's TLS certificate."]
    pub ca: Option<Vec<u8>>,
}

impl PluginSetup {
    #[doc = r" Creates an empty plugin setup with no endpoint, no options, and no CA certificate."]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            endpoint: None,
            options: Vec::new(),
            ca: None,
        }
    }

    #[doc = r" Sets the user-supplied endpoint URL."]
    #[must_use]
    pub fn with_endpoint(mut self, endpoint: impl Into<Option<String>>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    #[doc = r" Sets the `NAME=VALUE` connector option choices."]
    #[must_use]
    pub fn with_options(mut self, options: Vec<String>) -> Self {
        self.options = options;
        self
    }

    #[doc = r" Sets the PEM certificate authority bytes for the endpoint's TLS server."]
    #[must_use]
    pub fn with_ca(mut self, ca: impl Into<Option<Vec<u8>>>) -> Self {
        self.ca = ca.into();
        self
    }
}

impl std::fmt::Debug for PluginSetup {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PluginSetup(<redacted>)")
    }
}

#[doc = r" Why a plugin connection's settings were refused; nothing is written."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum PluginSetupError {
    #[doc = r" The connection's plugin is not installed, is not a connector, or cannot be loaded."]
    #[error(transparent)]
    Plugin(#[from] PluginStoreError),
    #[doc = r" The endpoint or an option does not suit the connector's manifest."]
    #[error(transparent)]
    Settings(#[from] ConnectorSettingsError),
    #[doc = r" A CA was given for a connection without an endpoint."]
    #[error(
        "a CA certificate requires an endpoint; remove the CA certificate when the connection has no endpoint"
    )]
    CaWithoutEndpoint,
    #[doc = r" The CA is not a PEM certificate bundle within its bound."]
    #[error(
        "the CA certificate must be a PEM certificate bundle of at most {maximum} bytes; check the file: {source}"
    )]
    InvalidCa {
        #[doc = r" The bound, in bytes."]
        maximum: usize,
        #[doc = r" Why the bundle was refused."]
        #[source]
        source: clams_http::Error,
    },
    #[doc = r" The connection is missing, inactive or not a plugin connection."]
    #[error(transparent)]
    Connection(#[from] PluginConnectionError),
    #[doc = r" The registration was refused."]
    #[error(transparent)]
    Registration(#[from] ConnectionRegistrationError),
    #[doc = r" The settings could not be stored."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[doc = r" The stored settings of `setup` once `manifest` accepts them."]
pub(super) fn checked(
    manifest: &Manifest,
    setup: &PluginSetup,
) -> Result<PluginConnectionConfiguration, PluginSetupError> {
    manifest.connector_input(setup.endpoint.as_deref(), &setup.options)?;
    let options: BTreeMap<String, String> = setup
        .options
        .iter()
        .filter_map(|choice| choice.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    Ok(PluginConnectionConfiguration {
        endpoint: setup.endpoint.clone(),
        options,
    })
}

#[doc = r" The TLS trust of the endpoint of `settings`: the bundled roots plus `ca`."]
pub(super) fn endpoint_trust(
    settings: &PluginConnectionConfiguration,
    ca: Option<&[u8]>,
) -> Result<Tls, PluginSetupError> {
    let Some(ca) = ca else {
        return Ok(Tls::WebPki);
    };
    if settings.endpoint.is_none() {
        return Err(PluginSetupError::CaWithoutEndpoint);
    }
    let maximum = CredentialFile::Ca.maximum_bytes(ConnectionKind::Plugin);
    Tls::from_trust(Trust::AdditionalPem(ca), maximum)
        .map_err(|source| PluginSetupError::InvalidCa { maximum, source })
}

#[doc = r" Checks `settings` and `ca` against `plugin`'s manifest and returns the validated connector"]
#[doc = r" input and optional endpoint for each plugin call."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`PluginSetupError`] when the manifest refuses the stored settings, for example after"]
#[doc = r" a plugin update, or the CA cannot be read."]
pub(crate) fn admit(
    plugin: &Plugin,
    settings: &PluginConnectionConfiguration,
    ca: Option<&[u8]>,
) -> Result<(ConnectorInput, Option<UserEndpoint>), PluginSetupError> {
    let given: Vec<String> = settings
        .options
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let input = plugin
        .manifest()
        .connector_input(settings.endpoint.as_deref(), &given)?;
    let tls = endpoint_trust(settings, ca)?;
    let endpoint = input
        .endpoint
        .as_deref()
        .map(|text| {
            UserEndpoint::parse(text, tls).map_err(|source| ConnectorSettingsError::Endpoint {
                plugin: plugin.manifest().id().clone(),
                source,
            })
        })
        .transpose()?;
    Ok((input, endpoint))
}

impl PluginConnection {
    #[doc = r" Resolves this connection's connector input and validated endpoint against `plugin`."]
    pub(crate) fn admit(
        &self,
        plugin: &Plugin,
    ) -> Result<(ConnectorInput, Option<UserEndpoint>), PluginSetupError> {
        admit(plugin, &self.settings, self.ca.as_deref())
    }
}
