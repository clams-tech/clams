#![doc = "Application-owned connection credentials stored separately from accounting configuration."]

use clams_ledger::{ConnectionId, Generation, OnchainSourceId, Revision};

#[doc = "The live connection and optional RPC source to which supplied credentials belong."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectionMaterialBinding {
    #[doc = "Connection whose application supplied this material."]
    pub connection_id: ConnectionId,
    #[doc = "Connection incarnation captured before credential validation."]
    pub generation: Generation,
    #[doc = "Configuration revision captured before credential validation."]
    pub configuration_revision: Revision,
    #[doc = "RPC source identity and revision, when cookie material is present."]
    pub source: Option<(OnchainSourceId, Revision)>,
}

#[doc = "Bounded, caller-validated credential inputs remembered only at an application's request."]
#[doc = "The record has no serialization contract and its formatting never reveals input bytes."]
#[derive(Clone, Eq, PartialEq)]
pub struct ConnectionMaterial {
    #[doc = "Captured durable authority for this application material."]
    pub binding: ConnectionMaterialBinding,
    #[doc = "Core Lightning rune file contents."]
    pub rune: Option<Vec<u8>>,
    #[doc = "LND macaroon file contents, exclusive with LNC pairing material."]
    pub macaroon: Option<Vec<u8>>,
    #[doc = "LNC pairing export file contents, exclusive with a direct macaroon."]
    pub lnc_pairing: Option<Vec<u8>>,
    #[doc = "NWC client secret file contents."]
    pub client_secret: Option<Vec<u8>>,
    #[doc = "Phoenixd limited-access password file contents."]
    pub password: Option<Vec<u8>>,
    #[doc = "Additional provider PEM trust file contents."]
    pub ca: Option<Vec<u8>>,
    #[doc = "Bitcoin Core cookie contents for the bound on-chain source."]
    pub rpc_cookie: Option<Vec<u8>>,
    #[doc = "Confidential Liquid descriptors containing viewing material only."]
    pub liquid_viewing: Option<Vec<u8>>,
    #[doc = "The refresh handle the Clams account server issued for a plugin connection."]
    pub plugin_secret: Option<Vec<u8>>,
}

impl std::fmt::Debug for ConnectionMaterial {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ConnectionMaterial(<redacted>)")
    }
}

mod configure;
mod read;
pub(crate) mod write;
pub(crate) use write::{
    clear_connection_rpc, configuration_changed, save_registered, source_changed,
};

