#![doc = "Runtime access retained after local NWC credentials and trust input validate."]

use clams_nwc::{NwcCredential, relay::RelaySettings};
use clams_storage_sqlite::api::catalogue::NwcConnectionConfiguration;
use std::fmt;

use super::{NwcConnectionError, config, config::ValidatedNwcState};

#[doc = r" Runtime access retained after local NWC credentials and trust input validate."]
#[doc = r""]
#[doc = r" This value is opaque and non-cloneable. It retains the validated connection and"]
#[doc = r" configuration together with the exact parsed"]
#[doc = r" credential and relay settings. It is not a relay permission or same-root"]
#[doc = r" identity token; consumption rechecks the current source authority."]
#[must_use]
pub struct PreparedNwcSyncAccess {
    state: ValidatedNwcState,
    credential: NwcCredential,
    relay_settings: RelaySettings,
}

impl PreparedNwcSyncAccess {
    pub(super) const fn captured_state(&self) -> &ValidatedNwcState {
        &self.state
    }

    pub(super) fn into_parts(self) -> (ValidatedNwcState, NwcCredential, RelaySettings) {
        (self.state, self.credential, self.relay_settings)
    }
}

impl fmt::Debug for PreparedNwcSyncAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PreparedNwcSyncAccess(<redacted>)")
    }
}

#[doc = r" Captures the credential and relay settings for an already validated state."]
pub(super) fn prepare_access(
    state: ValidatedNwcState,
    client_secret_hex: &str,
    additional_root_pem: Option<&[u8]>,
) -> Result<PreparedNwcSyncAccess, NwcConnectionError> {
    let (credential, relay_settings) =
        checked_access(&state.settings, client_secret_hex, additional_root_pem)?;
    Ok(PreparedNwcSyncAccess {
        state,
        credential,
        relay_settings,
    })
}

#[doc = r" Parses the client secret, checks it derives the configured client key, and builds the"]
#[doc = r" relay settings with the optional additional root, without relay I/O."]
pub(super) fn checked_access(
    settings: &NwcConnectionConfiguration,
    client_secret_hex: &str,
    additional_root_pem: Option<&[u8]>,
) -> Result<(NwcCredential, RelaySettings), NwcConnectionError> {
    let credential =
        NwcCredential::parse_hex(client_secret_hex).map_err(NwcConnectionError::Credential)?;
    if credential.client_pubkey() != settings.namespace.client_pubkey() {
        return Err(NwcConnectionError::InvalidCredential);
    }
    let relay_settings = config::relay_settings(settings, additional_root_pem)?;
    Ok((credential, relay_settings))
}
