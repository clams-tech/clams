#![doc = r" What a plugin's authorization calls take and return: the user's account key, the page to open, the opaque poll state and the outcome."]

use std::fmt;

use crate::input::Credential;

#[doc = r" Longest authorization page URL the host accepts from a plugin."]
pub const MAX_AUTHORIZATION_URL_BYTES: usize = 2048;
#[doc = r" Largest poll state the host accepts from a plugin."]
pub const MAX_POLL_STATE_BYTES: usize = 64 * 1024;

#[doc = r" The user's Clams account key, handed to a plugin only to start authorization. Debug output never shows it."]
#[derive(Clone, PartialEq, Eq)]
pub struct AccountKey(Vec<u8>);

impl AccountKey {
    #[doc = r" Wraps the key bytes as the user supplied them, surrounding whitespace trimmed."]
    #[must_use]
    pub const fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub(crate) fn lower(&self) -> Vec<u8> {
        self.0.clone()
    }

    #[doc = r" The key bytes, for redacting them from the plugin's text."]
    pub(crate) fn secret(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for AccountKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountKey(<redacted>)")
    }
}

#[doc = r" The plugin's opaque authorization state, passed back unchanged on every poll; `Debug` is"]
#[doc = r" redacted because it may be a bearer token."]
#[derive(Clone, PartialEq, Eq)]
pub struct PollState(pub(crate) Vec<u8>);

impl fmt::Debug for PollState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PollState(<redacted>)")
    }
}

impl PollState {
    #[doc = r" The state's bytes, for redacting them from anything the plugin reports."]
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

#[doc = r" A started authorization: the page the user approves it on, and the state to poll with."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizationStart {
    #[doc = r" An https URL on one of the plugin's approved origins, at most"]
    #[doc = r" [`MAX_AUTHORIZATION_URL_BYTES`] bytes."]
    pub url: String,
    #[doc = r" What the next poll hands back to the plugin."]
    pub poll_state: PollState,
}

#[doc = r" Where an authorization stands."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthorizationStatus {
    #[doc = r" The user has not answered yet; poll again."]
    Pending,
    #[doc = r" The user approved; the connection's credential to save."]
    Authorized(Credential),
    #[doc = r" The user denied or the authorization failed, with the plugin's reason as printable,"]
    #[doc = r" bounded display text."]
    Denied(String),
}
