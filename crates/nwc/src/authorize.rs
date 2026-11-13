#![doc = r" Authorization of a read-only NWC connection from its info event and permitted methods."]
use crate::{DecryptedResponse, InfoEvent, NwcError, NwcPublicConfig, records::source_network};
use clams_source::nwc::{AuthorizationTtl, NwcNetwork};
use clams_source::nwc::{Request, Response};
use std::fmt;

const REQUIRED_METHODS: [&str; 2] = ["get_info", "list_transactions"];
const ALLOWED_METHODS: [&str; 6] = [
    "get_info",
    "list_transactions",
    "lookup_payment",
    "get_balance",
    "get_budget",
    "lookup_invoice",
];

#[doc = r" Short-lived authority from a per-connection `get_info` declaration."]
#[doc = r""]
#[doc = r" This value is not serializable or cloneable. It authorizes only the closed"]
#[doc = r" request variants exposed by `clams_source::nwc::Request` and only"]
#[doc = r" during its explicit interval."]
pub struct AuthorizedReadOnlyConnection {
    pub(crate) service_pubkey: [u8; 32],
    pub(crate) client_pubkey: [u8; 32],
    pub(crate) info_event_id: [u8; 32],
    get_info_response_id: [u8; 32],
    network: NwcNetwork,
    pub(crate) authorized_at: u64,
    pub(crate) expires_at: u64,
}

impl AuthorizedReadOnlyConnection {
    #[doc = r" Bitcoin network the wallet reported in `get_info`."]
    #[must_use]
    pub const fn network(&self) -> NwcNetwork {
        self.network
    }

    #[doc = r" Inclusive start of the authorization interval."]
    #[must_use]
    pub const fn authorized_at(&self) -> u64 {
        self.authorized_at
    }

    #[doc = r" Inclusive end of the authorization interval."]
    #[must_use]
    pub const fn expires_at(&self) -> u64 {
        self.expires_at
    }

    #[doc = r" Decrypted `get_info` response event identifier."]
    #[must_use]
    pub const fn get_info_response_id(&self) -> [u8; 32] {
        self.get_info_response_id
    }
}

impl fmt::Debug for AuthorizedReadOnlyConnection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuthorizedReadOnlyConnection")
            .field("network", &self.network)
            .field("authorized_at", &self.authorized_at)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

#[doc = r" Establishes short-lived read-only authority from exact bootstrap exchange."]
#[doc = r""]
#[doc = r" The kind-13194 info event proves NIP-44 v2 negotiation only. Authority comes"]
#[doc = r" from the successful encrypted `get_info.methods` declaration for this"]
#[doc = r" connection. No mutation probe is performed."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects mixed connection/bootstrap exchange, malformed `get_info`, an"]
#[doc = r" unsupported reported network, missing required methods, any method outside the closed"]
#[doc = r" reviewed read-only set, or authorization lifetime overflow."]
pub fn authorize_read_only(
    config: &NwcPublicConfig,
    info: &InfoEvent,
    response: &DecryptedResponse,
    ttl: AuthorizationTtl,
) -> Result<AuthorizedReadOnlyConnection, NwcError> {
    validate_bindings(config, info, response)?;
    let decoded = response
        .decoded
        .as_ref()
        .map_err(|error| NwcError::GetInfoDecode(*error))?;
    let Response::GetInfo(Ok(get_info)) = &decoded.response else {
        return Err(NwcError::GetInfoRequired);
    };
    let network = source_network(&get_info.network).ok_or(NwcError::UnsupportedNetwork)?;
    for required in REQUIRED_METHODS {
        if !get_info.methods.iter().any(|method| method == required) {
            return Err(NwcError::MissingRequiredMethod);
        }
    }
    if get_info
        .methods
        .iter()
        .any(|method| !ALLOWED_METHODS.contains(&method.as_str()))
    {
        return Err(NwcError::UnsupportedMethodAuthority);
    }
    let authorized_at = response.received_at;
    if authorized_at == 0 {
        return Err(NwcError::InvalidTime);
    }
    let expires_at = authorized_at
        .checked_add(ttl.seconds())
        .ok_or(NwcError::TimeOverflow)?;
    Ok(AuthorizedReadOnlyConnection {
        service_pubkey: response.service_pubkey,
        client_pubkey: response.client_pubkey,
        info_event_id: info.event.event_id(),
        get_info_response_id: response.event.event_id(),
        network,
        authorized_at,
        expires_at,
    })
}

fn validate_bindings(
    config: &NwcPublicConfig,
    info: &InfoEvent,
    response: &DecryptedResponse,
) -> Result<(), NwcError> {
    if !matches!(&response.request, Request::GetInfo)
        || config.service_pubkey() != info.service_pubkey
        || config.service_pubkey() != response.service_pubkey
        || info.event.event_id() != response.info_event_id
    {
        return Err(NwcError::BindingMismatch);
    }
    Ok(())
}
