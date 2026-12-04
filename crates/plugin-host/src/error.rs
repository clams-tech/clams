#![doc = r" Why loading or calling a plugin failed; messages name the plugin and never carry its credential."]

use std::time::Duration;

use clams_journal::plugin::PluginId;

use crate::manifest::PluginKind;

#[doc = r" Maximum bytes of a plugin's own error text kept in [`PluginError::Failed`]."]
pub const MAX_PLUGIN_MESSAGE_BYTES: usize = 512;

#[doc = r" A plugin that could not be loaded, ran out of a bound, broke the sandbox or"]
#[doc = r" returned output the host rejects. Nothing it returned has been accepted."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[doc = r" The engine could not be configured or the file is not a WebAssembly component."]
    #[error("plugin {plugin} is not a loadable WebAssembly component: {message}")]
    Load {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The runtime's reason."]
        message: String,
    },
    #[doc = r" The component imports something its world does not allow: a connector anything other"]
    #[doc = r" than its declared `clams:connector/http` interface, a report plugin anything at all."]
    #[error("plugin {plugin} imports {}; {rule}", imports.join(", "))]
    ForbiddenImports {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" Every import the host does not provide."]
        imports: Vec<String>,
        #[doc = r" The import rule of the plugin's world."]
        rule: &'static str,
    },
    #[doc = r" The manifest names a world of another kind than the caller runs."]
    #[error("plugin {plugin} is a {found} plugin, not a {expected} plugin")]
    Kind {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The kind the caller runs."]
        expected: PluginKind,
        #[doc = r" The kind the manifest names."]
        found: PluginKind,
    },
    #[doc = r" The component does not export its world's interface with the expected types."]
    #[error(
        "plugin {plugin} does not export its world's interface as this host expects: {message}"
    )]
    Interface {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The runtime's reason."]
        message: String,
    },
    #[doc = r" The plugin fetched a URL outside the origins approved at install."]
    #[error(
        "plugin {plugin} tried to reach {origin}, which its manifest does not approve; the call was stopped"
    )]
    OriginRefused {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The refused origin, or `a non-HTTPS URL`."]
        origin: String,
    },
    #[doc = r" The call was cancelled by the caller."]
    #[error("plugin {plugin} was cancelled")]
    Cancelled {
        #[doc = r" The plugin."]
        plugin: PluginId,
    },
    #[doc = r" The call ran longer than its wall-time bound."]
    #[error("plugin {plugin} ran longer than {} seconds and was stopped", limit.as_secs())]
    WallTime {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The wall-time bound."]
        limit: Duration,
    },
    #[doc = r" The plugin tried to grow its memory past the bound."]
    #[error("plugin {plugin} tried to use more than {limit_bytes} bytes of memory and was stopped")]
    Memory {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The memory bound."]
        limit_bytes: usize,
    },
    #[doc = r" The plugin tried to grow its tables past the bound."]
    #[error(
        "plugin {plugin} tried to allocate more than {limit_elements} table elements and was stopped"
    )]
    TableLimit {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The table element bound."]
        limit_elements: usize,
    },
    #[doc = r" The plugin trapped."]
    #[error("plugin {plugin} crashed: {message}")]
    Trap {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The runtime's reason."]
        message: String,
    },
    #[doc = r" The plugin reports the saved credential was revoked, expired, or rejected."]
    #[error("plugin {plugin} requires re-authorization: {message}")]
    ReauthorizationRequired {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's redacted message."]
        message: String,
    },
    #[doc = r" The plugin reports its stored license is missing, expired, or invalid."]
    #[error("plugin {plugin} license invalid: {message}")]
    LicenseInvalid {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's redacted message."]
        message: String,
    },
    #[doc = r" The provider rate-limited the plugin."]
    #[error("plugin {plugin} was rate-limited{}", retry_after_label(*retry_after_secs))]
    RateLimited {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" Optional retry delay in seconds reported by the provider."]
        retry_after_secs: Option<u32>,
    },
    #[doc = r" The plugin encountered a transient network or upstream error; retrying later is safe."]
    #[error("plugin {plugin} transient failure: {message}")]
    Transient {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's redacted message."]
        message: String,
    },
    #[doc = r" The plugin rejected the supplied credential, poll state, or stored record."]
    #[error("plugin {plugin} rejected input: {message}")]
    Rejected {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's redacted message."]
        message: String,
    },
    #[doc = r" The plugin reported its own failure, such as a provider or network error."]
    #[error("plugin {plugin} failed: {message}")]
    Failed {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The plugin's text, printable ASCII, at most [`MAX_PLUGIN_MESSAGE_BYTES`] bytes."]
        message: String,
    },
    #[doc = r" The plugin returned output that is not valid for its world; nothing was kept."]
    #[error("plugin {plugin} returned invalid output{}: {reason}", provider_label(provider.as_deref()))]
    InvalidOutput {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The provider record the output is about, when it is about one."]
        provider: Option<String>,
        #[doc = r" What is invalid."]
        reason: String,
    },
}

fn provider_label(provider: Option<&str>) -> String {
    provider.map_or_else(String::new, |id| format!(" for provider record {id}"))
}

fn retry_after_label(seconds: Option<u32>) -> String {
    seconds.map_or_else(
        || "; try again later".to_owned(),
        |secs| format!("; retry after {secs} seconds"),
    )
}

#[doc = r" What replaces a secret the plugin echoed in its own text."]
const REDACTED: &str = "<redacted>";

#[doc = r" `text` with every occurrence of each of `secrets`, such as the credential or license the call"]
#[doc = r" was given, replaced, longest first so a shorter secret never splits a longer one; an empty"]
#[doc = r" secret leaves it unchanged."]
#[must_use]
pub fn redacted(text: &str, secrets: &[&[u8]]) -> String {
    let mut ordered = secrets.to_vec();
    ordered.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    let mut text = text.to_owned();
    for secret in ordered {
        let secret = String::from_utf8_lossy(secret);
        if !secret.is_empty() {
            text = text.replace(secret.as_ref(), REDACTED);
        }
    }
    text
}

#[doc = r" Keeps a plugin's own text free of `secrets`, printable ASCII and bounded before it enters an"]
#[doc = r" error. The secrets are replaced before the text is cut, so no prefix of one survives the bound."]
pub(crate) fn plugin_text(text: &str, secrets: &[&[u8]]) -> String {
    redacted(text, secrets)
        .chars()
        .map(|character| {
            if character.is_ascii_graphic() || character == ' ' {
                character
            } else {
                '?'
            }
        })
        .take(MAX_PLUGIN_MESSAGE_BYTES)
        .collect()
}

