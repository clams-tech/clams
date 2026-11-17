#![doc = r" Why loading or calling a plugin failed; messages name the plugin and never carry its credential."]

use std::time::Duration;

use clams_journal::plugin::PluginId;

use crate::manifest::PluginKind;

#[doc = r" Maximum bytes of a plugin's own error text kept in [`PluginError::Failed`]."]
pub const MAX_PLUGIN_MESSAGE_BYTES: usize = 512;

#[doc = r" A plugin that could not be loaded, ran out of a bound, broke the sandbox or"]
#[doc = r" returned output the host rejects. Nothing it returned has been accepted."]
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
    #[doc = r" The component imports something its world does not allow: a connector anything but"]
    #[doc = r" `clams:connector/http@1.0.0`, a report plugin anything at all."]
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
    #[doc = r" The call ran longer than its wall-time bound."]
    #[error("plugin {plugin} ran longer than {} seconds and was stopped", limit.as_secs())]
    WallTime {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The wall-time bound."]
        limit: Duration,
    },
    #[doc = r" The plugin tried to grow its memory or tables past the bound."]
    #[error("plugin {plugin} tried to use more than {limit_bytes} bytes of memory and was stopped")]
    Memory {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The memory bound."]
        limit_bytes: usize,
    },
    #[doc = r" The plugin trapped."]
    #[error("plugin {plugin} crashed: {message}")]
    Trap {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The runtime's reason."]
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

