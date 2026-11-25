#![doc = r" What one sync-page call hands a plugin: its credential, cursor, ephemeral session state, sync mode, clock, optional endpoint/options and license."]

use std::fmt;

use crate::license::License;
use crate::wit;

#[doc = r" Maximum bytes of ephemeral in-memory `session-state` carried between sync pages."]
pub const MAX_SESSION_STATE_BYTES: usize = 64 * 1024;
#[doc = r" Maximum bytes of a rotated credential returned by `sync-page`."]
pub const MAX_ROTATED_CREDENTIAL_BYTES: usize = 16 * 1024;

#[doc = r" The plugin connection's secret, such as an account-server refresh handle. Debug output never shows it."]
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(Vec<u8>);

impl Credential {
    #[doc = r" Wraps the stored secret bytes."]
    #[must_use]
    pub const fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    #[doc = r" The secret bytes, for storing them as the connection's private material."]
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    #[doc = r" Borrows the raw secret bytes."]
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn lower(&self) -> Vec<u8> {
        self.0.clone()
    }

    #[doc = r" The secret bytes and every non-empty line, for redacting single- or multi-line"]
    #[doc = r" credentials (such as JSON or PEM keys) from the plugin's text."]
    pub(crate) fn secrets(&self) -> impl Iterator<Item = &[u8]> {
        secret_lines(&self.0)
    }
}

pub(crate) fn secret_lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::once(bytes).chain(
        bytes
            .split(|byte| matches!(byte, b'\n' | b'\r'))
            .map(u8_trim_ascii)
            .filter(|line| !line.is_empty()),
    )
}

fn u8_trim_ascii(bytes: &[u8]) -> &[u8] {
    bytes.trim_ascii()
}

impl fmt::Debug for Credential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Credential(<redacted>)")
    }
}

#[doc = r" Whether the plugin resumes from its cursor or starts over."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncMode {
    #[doc = r" Fetch the provider's full history."]
    Full,
    #[doc = r" Resume from the cursor."]
    Incremental,
}

#[doc = r" The complete input of one sync-page call."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    #[doc = r" The connection's credential."]
    pub credential: Credential,
    #[doc = r" The cursor the plugin returned last, as stored; `None` before the first page."]
    pub cursor: Option<Vec<u8>>,
    #[doc = r" Ephemeral in-memory state from the previous page of this sync; never persisted."]
    pub session_state: Option<Vec<u8>>,
    #[doc = r" Full or incremental sync."]
    pub mode: SyncMode,
    #[doc = r" The current time in Unix milliseconds; plugins have no clock of their own."]
    pub now_millis: i64,
    #[doc = r" The connection's endpoint, exactly when the manifest sets `user_endpoint = true`."]
    pub endpoint: Option<String>,
    #[doc = r" The connection's options as [`crate::ConnectorInput`] resolves them."]
    pub options: Vec<(String, String)>,
    #[doc = r" The stored license, exactly when the plugin's manifest declares `[license]`."]
    pub license: Option<License>,
}

impl PageRequest {
    pub(crate) fn lower(&self) -> wit::PageInput {
        wit::PageInput {
            credential: self.credential.lower(),
            cursor: self.cursor.clone(),
            session_state: self.session_state.clone(),
            mode: match self.mode {
                SyncMode::Full => wit::Mode::Full,
                SyncMode::Incremental => wit::Mode::Incremental,
            },
            now_millis: self.now_millis,
            endpoint: self.endpoint.clone(),
            options: self.options.clone(),
            license: self
                .license
                .as_ref()
                .map(|license| wit::license(license, self.now_millis.div_euclid(1000))),
        }
    }

    #[doc = r" The credential, session state and license bytes, for redacting them from the plugin's text."]
    pub(crate) fn secrets(&self) -> Vec<&[u8]> {
        let mut secrets: Vec<&[u8]> = self.credential.secrets().collect();
        if let Some(session) = self.session_state.as_deref() {
            secrets.extend(secret_lines(session));
        }
        secrets.extend(self.license.iter().flat_map(License::secrets));
        secrets
    }
}
