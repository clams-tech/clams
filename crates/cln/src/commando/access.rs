#![doc = r" Endpoint, rune and limits bundle needed to build a Commando client."]
use std::fmt;

use lnsocket::bitcoin::secp256k1::PublicKey;
use tokio::runtime::Builder;

use crate::{ClnRuneCredential, Limits};

use super::{CommandoClient, CommandoEndpoint, CommandoError};

#[doc = r" Locally validated Commando material, prepared without runtime or network setup."]
pub struct CommandoAccess {
    pub(super) inner: Access,
}

impl CommandoAccess {
    #[doc = r" Validate the endpoint's node identity against the selected source."]
    #[doc = r""]
    #[doc = r" Preparation does not create a runtime or resolve the endpoint. The"]
    #[doc = r" validated rune remains private and is consumed by [`CommandoClient::from_access`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns `InvalidEndpoint` when the expected node identity differs."]
    pub fn new(
        endpoint: CommandoEndpoint,
        expected_node_id: PublicKey,
        credential: ClnRuneCredential,
        limits: Limits,
    ) -> Result<Self, CommandoError> {
        Ok(Self {
            inner: Access::new(endpoint, expected_node_id, credential, limits)?,
        })
    }
}

impl fmt::Debug for CommandoAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CommandoAccess(<redacted>)")
    }
}

pub(super) struct Access {
    endpoint: CommandoEndpoint,
    credential: ClnRuneCredential,
    limits: Limits,
}

impl Access {
    pub(super) fn new(
        endpoint: CommandoEndpoint,
        expected_node_id: PublicKey,
        credential: ClnRuneCredential,
        limits: Limits,
    ) -> Result<Self, CommandoError> {
        if endpoint.node_id() != expected_node_id {
            return Err(CommandoError::InvalidEndpoint);
        }
        Ok(Self {
            endpoint,
            credential,
            limits,
        })
    }

    pub(super) fn into_client(
        self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<CommandoClient, CommandoError> {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .or(Err(CommandoError::RuntimeSetup))?;
        Ok(CommandoClient {
            endpoint: self.endpoint,
            credential: self.credential,
            limits: self.limits,
            runtime,
            socket: None,
            poisoned: false,
            proxy: proxy.cloned(),
        })
    }
}
