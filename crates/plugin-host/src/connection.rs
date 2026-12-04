#![doc = r" What one connector connection configures: its user endpoint and option choices, checked against the plugin's manifest into what each sync page receives."]

use std::fmt;

use clams_http::{ApiRoot, Cleartext, Tls};
use clams_journal::plugin::PluginId;
use url::Url;

use crate::manifest::{Manifest, OptionError, PluginOption, resolve_options};

#[doc = r" A connection's endpoint: an `https://` URL, or `http://` to a literal loopback address, and"]
#[doc = r" the TLS trust its server needs. The plugin may reach its origin in addition to the manifest's."]
#[derive(Clone)]
pub struct UserEndpoint {
    text: String,
    url: Url,
    tls: Tls,
}

impl UserEndpoint {
    #[doc = r" Validates `text` as an endpoint whose server `tls` trusts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`EndpointError`] for text that is not an `https://` URL, or `http://` to a literal"]
    #[doc = r" loopback address, without a user, query or fragment."]
    pub fn parse(text: &str, tls: Tls) -> Result<Self, EndpointError> {
        Ok(Self {
            url: endpoint_url(text)?,
            text: text.to_owned(),
            tls,
        })
    }

    #[doc = r" The endpoint as configured, which is what the plugin receives."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub(crate) const fn url(&self) -> &Url {
        &self.url
    }

    pub(crate) const fn tls(&self) -> &Tls {
        &self.tls
    }
}

impl fmt::Debug for UserEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UserEndpoint")
            .field("url", &self.text)
            .finish_non_exhaustive()
    }
}

fn endpoint_url(text: &str) -> Result<Url, EndpointError> {
    ApiRoot::parse(text, Cleartext::LiteralLoopback).map_err(|source| EndpointError { source })?;
    Url::parse(text).map_err(|source| EndpointError {
        source: clams_http::Error::Url(source),
    })
}

#[doc = r" Why an endpoint was refused."]
#[derive(Debug, thiserror::Error)]
#[error(
    "the endpoint must be an https:// URL, or http:// to a literal loopback address such as http://127.0.0.1:8080, without a user, query or fragment"
)]
pub struct EndpointError {
    #[source]
    source: clams_http::Error,
}

#[doc = r" A connection's checked endpoint and every declared option with a value, given or default, in"]
#[doc = r" declaration order, as plugin calls receive them."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectorInput {
    #[doc = r" The endpoint, exactly when the manifest sets `user_endpoint = true`."]
    pub endpoint: Option<String>,
    #[doc = r" Every declared option with its resolved typed value."]
    pub options: Vec<PluginOption>,
}

impl ConnectorInput {
    #[doc = r" Constructs resolved connector input from an optional endpoint and resolved options."]
    #[must_use]
    pub const fn new(endpoint: Option<String>, options: Vec<PluginOption>) -> Self {
        Self { endpoint, options }
    }
}

#[doc = r" Why a connection's endpoint or options do not suit its connector's manifest."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum ConnectorSettingsError {
    #[doc = r" An endpoint was given for a connector whose manifest does not set `user_endpoint = true`."]
    #[error(
        "plugin {plugin} contacts only the origins its manifest approves and takes no endpoint"
    )]
    EndpointNotAccepted {
        #[doc = r" The connector."]
        plugin: PluginId,
    },
    #[doc = r" No endpoint was given for a connector whose manifest sets `user_endpoint = true`."]
    #[error(
        "plugin {plugin} syncs from a configured server and requires an https:// endpoint URL, or http:// to a literal loopback address"
    )]
    EndpointRequired {
        #[doc = r" The connector."]
        plugin: PluginId,
    },
    #[doc = r" The endpoint is not a URL the host admits."]
    #[error("plugin {plugin} cannot use that endpoint: {source}")]
    Endpoint {
        #[doc = r" The connector."]
        plugin: PluginId,
        #[doc = r" What is wrong with it."]
        #[source]
        source: EndpointError,
    },
    #[doc = r" An option choice is malformed, unknown, repeated, invalid or missing."]
    #[error(transparent)]
    Option(#[from] OptionError),
}

impl Manifest {
    #[doc = r" Checks a connection's `endpoint` and `NAME=VALUE` option choices against this connector"]
    #[doc = r" manifest: the endpoint exactly when it sets `user_endpoint = true`, and the options against"]
    #[doc = r" its `[[options]]` declarations."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`ConnectorSettingsError`] naming the refused endpoint or option and how to fix it."]
    pub fn connector_input(
        &self,
        endpoint: Option<&str>,
        options: &[String],
    ) -> Result<ConnectorInput, ConnectorSettingsError> {
        let plugin = self.id().clone();
        match (endpoint, self.user_endpoint()) {
            (Some(_), false) => return Err(ConnectorSettingsError::EndpointNotAccepted { plugin }),
            (None, true) => return Err(ConnectorSettingsError::EndpointRequired { plugin }),
            (Some(text), true) => {
                endpoint_url(text)
                    .map_err(|source| ConnectorSettingsError::Endpoint { plugin, source })?;
            }
            (None, false) => {}
        }
        let options = resolve_options(self.id().as_str(), self.connector_options(), options)?;
        Ok(ConnectorInput {
            endpoint: endpoint.map(str::to_owned),
            options,
        })
    }
}
