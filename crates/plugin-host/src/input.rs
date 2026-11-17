#![doc = r" What one sync-page call hands a plugin: its credential, its cursor, the sync mode, the current time and its license, and nothing else."]

use std::fmt;

use crate::license::License;
use crate::wit;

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

    pub(crate) fn lower(&self) -> Vec<u8> {
        self.0.clone()
    }

    #[doc = r" The secret bytes, for redacting them from the plugin's text."]
    pub(crate) fn secret(&self) -> &[u8] {
        &self.0
    }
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

#[doc = r" The complete input of one sync-page call. The plugin sees exactly these five facts."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    #[doc = r" The connection's credential."]
    pub credential: Credential,
    #[doc = r" The cursor the plugin returned last, as stored; `None` before the first page."]
    pub cursor: Option<Vec<u8>>,
    #[doc = r" Full or incremental sync."]
    pub mode: SyncMode,
    #[doc = r" The current time in Unix milliseconds; plugins have no clock of their own."]
    pub now_millis: i64,
    #[doc = r" The stored license, exactly when the plugin's manifest declares `[license]`."]
    pub license: Option<License>,
}

impl PageRequest {
    pub(crate) fn lower(&self) -> wit::PageInput {
        wit::PageInput {
            credential: self.credential.lower(),
            cursor: self.cursor.clone(),
            mode: match self.mode {
                SyncMode::Full => wit::Mode::Full,
                SyncMode::Incremental => wit::Mode::Incremental,
            },
            now_millis: self.now_millis,
            license: self
                .license
                .as_ref()
                .map(|license| wit::license(license, self.now_millis.div_euclid(1000))),
        }
    }

    #[doc = r" The credential and license bytes, for redacting them from the plugin's text."]
    pub(crate) fn secrets(&self) -> Vec<&[u8]> {
        let mut secrets = vec![self.credential.secret()];
        secrets.extend(self.license.iter().flat_map(License::secrets));
        secrets
    }
}
