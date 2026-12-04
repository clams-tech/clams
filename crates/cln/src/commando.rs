#![doc = r" Commando client that tunnels CLN RPC requests over a Lightning peer connection."]
use std::{fmt, net::SocketAddr, time::Instant};

use clams_http::{bounded_deadline, ensure_unexpired};
use clams_source::cln_rest::Request;
use lnsocket::{
    LNSocket,
    bitcoin::secp256k1::{SecretKey, rand},
    commando::CommandoCommand,
};
use tokio::{runtime::Runtime, time::error::Elapsed};

use crate::{ClnRuneCredential, Limits};

mod access;
mod reply;
mod types;
pub use access::CommandoAccess;
pub use types::{
    CommandoEndpoint, CommandoError, CommandoResponse, MAX_COMMANDO_FRAGMENT_BYTES,
    MAX_COMMANDO_FRAGMENTS,
};

#[doc = r" Serial, bounded raw Commando transport with no retry or reconnect behavior."]
pub struct CommandoClient {
    endpoint: CommandoEndpoint,
    credential: ClnRuneCredential,
    limits: Limits,
    runtime: Runtime,
    socket: Option<LNSocket>,
    poisoned: bool,
    proxy: Option<clams_source::proxy::TorProxy>,
}

impl CommandoClient {
    #[doc = r" Creates a lazy client for one endpoint, validated rune, and finite bounds."]
    #[doc = r""]
    #[doc = r" The remote pubkey in `endpoint` must agree with `expected_node_id`. Opening"]
    #[doc = r" the client does not make a network request."]
    #[doc = "The optional proxy routes onion peers; clearnet peers connect directly."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects endpoint identity mismatch or runtime setup failure."]
    pub fn new(
        endpoint: CommandoEndpoint,
        expected_node_id: lnsocket::bitcoin::secp256k1::PublicKey,
        credential: ClnRuneCredential,
        limits: Limits,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<Self, CommandoError> {
        Self::from_access(
            CommandoAccess::new(endpoint, expected_node_id, credential, limits)?,
            proxy,
        )
    }

    #[doc = r" Consume locally validated material into the existing lazy client."]
    #[doc = r""]
    #[doc = r" The current-thread runtime is created here; the access value itself does"]
    #[doc = r" not resolve or contact the endpoint."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns `RuntimeSetup` if the current-thread runtime cannot be created."]
    pub fn from_access(
        access: CommandoAccess,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<Self, CommandoError> {
        access.inner.into_client(proxy)
    }

    #[doc = r" Fetches one exact reply, retaining the complete bounded response envelope."]
    #[doc = r""]
    #[doc = r" The single deadline covers DNS resolution, TCP and Noise setup, the init"]
    #[doc = r" exchange, command write, and all reply fragments. Errors after encrypted"]
    #[doc = r" exchange begins poison this session. Local validation and bounded DNS"]
    #[doc = r" failures before connection starts do not consume a session. Recovery opens"]
    #[doc = r" a fresh client rather than retrying or reconnecting here."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a timeout, transport, framing, or byte bound."]
    pub fn fetch(
        &mut self,
        request: &Request,
        request_id: u64,
    ) -> Result<CommandoResponse, CommandoError> {
        self.fetch_with_deadline(*request, request_id, None)
    }

    #[doc = r" Fetch one closed command before both the configured timeout and deadline."]
    #[doc = r""]
    #[doc = r" This takes the copyable request by value so callers bind one exact"]
    #[doc = r" command value to the supplied absolute deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same closed failures as [`Self::fetch`]."]
    pub fn fetch_until(
        &mut self,
        request: Request,
        request_id: u64,
        deadline: Instant,
    ) -> Result<CommandoResponse, CommandoError> {
        self.fetch_with_deadline(request, request_id, Some(deadline))
    }

    fn fetch_with_deadline(
        &mut self,
        request: Request,
        request_id: u64,
        requested_deadline: Option<Instant>,
    ) -> Result<CommandoResponse, CommandoError> {
        if request_id == 0 {
            return Err(CommandoError::InvalidResponse);
        }
        if self.poisoned {
            return Err(CommandoError::Transport);
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(CommandoError::NestedRuntime);
        }
        let deadline = bounded_deadline(self.limits.timeout(), requested_deadline)?;
        ensure_unexpired(deadline)?;
        self.fetch_at(request, request_id, deadline)
    }

    fn fetch_at(
        &mut self,
        request: Request,
        request_id: u64,
        deadline: Instant,
    ) -> Result<CommandoResponse, CommandoError> {
        let onion = crate::is_onion_host(self.endpoint.host());
        if onion && self.proxy.is_none() {
            return Err(CommandoError::TorProxyRequired);
        }
        let resolved_address = if self.socket.is_none() && !onion {
            Some(
                clams_dns::resolve(self.endpoint.host(), self.endpoint.port(), deadline)
                    .map_err(map_dns_error)?,
            )
        } else {
            None
        };
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or(CommandoError::Timeout)?;
        let runtime = &self.runtime;
        let endpoint = &self.endpoint;
        let credential = &self.credential;
        let max_response_bytes = self.limits.max_response_bytes();
        let socket = &mut self.socket;
        let proxy = self.proxy.as_ref();
        let result = runtime.block_on(async {
            tokio::time::timeout(remaining, async {
                if socket.is_none() {
                    *socket = Some(connect(endpoint, resolved_address, proxy).await?);
                }
                fetch_inner(
                    credential,
                    request,
                    request_id,
                    max_response_bytes,
                    socket.as_mut().ok_or(CommandoError::Transport)?,
                )
                .await
            })
            .await
        });
        let result = match result {
            Err(Elapsed { .. }) => Err(CommandoError::Timeout),
            Ok(Ok(_)) if Instant::now() >= deadline => Err(CommandoError::Timeout),
            Ok(result) => result,
        };
        if result.is_err() {
            self.poisoned = true;
            self.socket = None;
        }
        result
    }
}

impl fmt::Debug for CommandoClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CommandoClient(<redacted>)")
    }
}

async fn fetch_inner(
    credential: &ClnRuneCredential,
    request: Request,
    request_id: u64,
    max_response_bytes: usize,
    socket: &mut LNSocket,
) -> Result<CommandoResponse, CommandoError> {
    let command = CommandoCommand::new(
        request_id,
        request.method().to_owned(),
        credential.expose_for_rune_header().to_owned(),
        request.parameters(),
        None,
    );
    socket
        .write(&command)
        .await
        .or(Err(CommandoError::Transport))?;
    let body = reply::read(socket, request_id, max_response_bytes).await?;
    Ok(CommandoResponse {
        request,
        request_id,
        body,
    })
}

async fn connect(
    endpoint: &CommandoEndpoint,
    address: Option<SocketAddr>,
    proxy: Option<&clams_source::proxy::TorProxy>,
) -> Result<LNSocket, CommandoError> {
    let secret = SecretKey::new(&mut rand::thread_rng());
    if crate::is_onion_host(endpoint.host()) {
        let proxy = proxy.ok_or(CommandoError::TorProxyRequired)?;
        let host = proxy.host();
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host
        };
        LNSocket::connect_and_init_with_tor_config(
            secret,
            endpoint.node_id(),
            &format!("{}:{}", endpoint.host(), endpoint.port()),
            Some(lnsocket::TorConfig::new(host, proxy.port())),
        )
        .await
        .or(Err(CommandoError::Transport))
    } else {
        LNSocket::connect_and_init(
            secret,
            endpoint.node_id(),
            &address.ok_or(CommandoError::Transport)?.to_string(),
        )
        .await
        .or(Err(CommandoError::Transport))
    }
}

const fn map_dns_error(error: clams_dns::Error) -> CommandoError {
    match error {
        clams_dns::Error::OnionAddressBlocked => CommandoError::TorProxyRequired,
        clams_dns::Error::Expired => CommandoError::Timeout,
        clams_dns::Error::InvalidInput
        | clams_dns::Error::Busy
        | clams_dns::Error::TooManyAddresses
        | clams_dns::Error::Startup
        | clams_dns::Error::Lookup
        | clams_dns::Error::Unavailable
        | _ => CommandoError::Transport,
    }
}
