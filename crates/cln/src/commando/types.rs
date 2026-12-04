#![doc = r" Commando endpoint, fragment limits and error types."]
use std::{fmt, str::FromStr};

use clams_http::Kind;
use clams_source::cln_rest::Request;
use lnsocket::bitcoin::secp256k1::PublicKey;

#[doc = " Maximum Commando data bytes in one accepted reply fragment."]
pub const MAX_COMMANDO_FRAGMENT_BYTES: usize = 65_000;
#[doc = " Maximum fragments consumed for one Commando response."]
pub const MAX_COMMANDO_FRAGMENTS: usize = 256;
const DEFAULT_COMMANDO_PORT: u16 = 9735;

#[doc = " Parsed `<node_pubkey>@host[:port]` Commando target."]
#[derive(Clone)]
pub struct CommandoEndpoint {
    node_id: PublicKey,
    host: String,
    port: u16,
}

impl CommandoEndpoint {
    #[doc = " Parses a bounded CLN node identity and TCP target."]
    #[doc = ""]
    #[doc = " IPv6 literals must be bracketed. The default TCP port is 9735."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects invalid identities, host names, or ports without exposing input."]
    pub fn parse(value: &str) -> Result<Self, CommandoError> {
        if value.is_empty()
            || value.len() > 8192
            || value.trim() != value
            || value.chars().any(char::is_control)
        {
            return Err(CommandoError::InvalidEndpoint);
        }
        let (node_text, address) = value
            .split_once('@')
            .ok_or(CommandoError::InvalidEndpoint)?;
        let node_id = PublicKey::from_str(node_text).or(Err(CommandoError::InvalidEndpoint))?;
        let (host, port) = parse_host_port(address)?;
        Ok(Self {
            node_id,
            host,
            port,
        })
    }

    #[doc = " Node identity carried by this endpoint; callers must match it to settings."]
    #[must_use]
    pub const fn node_id(&self) -> PublicKey {
        self.node_id
    }

    pub(super) fn host(&self) -> &str {
        &self.host
    }

    pub(super) const fn port(&self) -> u16 {
        self.port
    }
}

impl fmt::Debug for CommandoEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CommandoEndpoint([redacted])")
    }
}

#[doc = " Closed, secret-free failures for one Commando connection or response."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum CommandoError {
    #[doc = " The node address does not use the supported bounded syntax."]
    #[error("invalid Core Lightning Commando endpoint")]
    InvalidEndpoint,
    #[doc = " An onion peer was requested without an explicit `SOCKS5h` Tor proxy."]
    #[error("Core Lightning Commando onion endpoint requires an explicit SOCKS5h Tor proxy")]
    TorProxyRequired,
    #[doc = " A current-thread transport runtime could not be created."]
    #[error("Core Lightning Commando runtime setup failed")]
    RuntimeSetup,
    #[doc = " Synchronous transport cannot block inside an existing async runtime."]
    #[error("Core Lightning Commando cannot run inside an async runtime")]
    NestedRuntime,
    #[doc = " DNS, TCP, Noise, init, or encrypted transport failed."]
    #[error("Core Lightning Commando transport failed")]
    Transport,
    #[doc = " The one request deadline elapsed."]
    #[error("Core Lightning Commando request timed out")]
    Timeout,
    #[doc = " A response fragment exceeded its independent bound."]
    #[error("Core Lightning Commando fragment exceeded its byte limit")]
    FragmentTooLarge,
    #[doc = " The complete raw response exceeded its configured byte bound."]
    #[error("Core Lightning Commando response exceeded its byte limit")]
    ResponseTooLarge,
    #[doc = " The peer returned too many fragments for one response."]
    #[error("Core Lightning Commando response exceeded its fragment limit")]
    TooManyFragments,
    #[doc = "The peer sent too many decoded gossip messages while one reply was pending."]
    #[error("Core Lightning Commando response exceeded its gossip message limit")]
    TooManyGossipMessages,
    #[doc = " The wire response had an unexpected request ID, message, or termination."]
    #[error("invalid Core Lightning Commando response framing")]
    InvalidResponse,
}

impl From<clams_http::Error> for CommandoError {
    fn from(error: clams_http::Error) -> Self {
        match error.kind() {
            Kind::Timeout => Self::Timeout,
            Kind::InvalidEndpoint => Self::InvalidEndpoint,
            Kind::TorProxyRequired => Self::TorProxyRequired,
            Kind::ResponseTooLarge => Self::ResponseTooLarge,
            Kind::InvalidLimits
            | Kind::InvalidCertificateAuthority
            | Kind::ClientSetup
            | Kind::DnsResolution
            | Kind::Busy
            | Kind::RequestEncoding
            | Kind::InvalidCredential
            | Kind::DisallowedAddress
            | Kind::Cancelled
            | Kind::Transport
            | _ => Self::Transport,
        }
    }
}

#[doc = " Exact bounded JSON-RPC reply body tied to one closed request."]
#[derive(Clone, PartialEq, Eq)]
pub struct CommandoResponse {
    #[doc = " Closed request that produced this response."]
    pub request: Request,
    #[doc = " Request ID matched in binary framing to the caller-supplied immutable work ID."]
    #[doc = " JSON-RPC envelope validation belongs to the source/storage decoder."]
    pub request_id: u64,
    #[doc = " Exact concatenated response bytes, including malformed JSON-RPC payloads."]
    pub body: Vec<u8>,
}

impl fmt::Debug for CommandoResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CommandoResponse")
            .field("request_id", &self.request_id)
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}

fn parse_host_port(address: &str) -> Result<(String, u16), CommandoError> {
    let (host, port) = if address.starts_with('[') {
        split_bracketed_host_port(address)?
    } else {
        split_plain_host_port(address)?
    };
    if port == 0 || host.is_empty() || host.len() > 253 {
        return Err(CommandoError::InvalidEndpoint);
    }
    if host.parse::<std::net::IpAddr>().is_err() && !is_valid_dns_name(&host) {
        return Err(CommandoError::InvalidEndpoint);
    }
    Ok((host, port))
}

fn split_bracketed_host_port(address: &str) -> Result<(String, u16), CommandoError> {
    let close = address.find(']').ok_or(CommandoError::InvalidEndpoint)?;
    let host = &address[1..close];
    if host.parse::<std::net::Ipv6Addr>().is_err() {
        return Err(CommandoError::InvalidEndpoint);
    }
    let suffix = address
        .get(close..)
        .and_then(|tail| tail.strip_prefix(']'))
        .ok_or(CommandoError::InvalidEndpoint)?;
    let port = if suffix.is_empty() {
        DEFAULT_COMMANDO_PORT
    } else {
        suffix
            .strip_prefix(':')
            .ok_or(CommandoError::InvalidEndpoint)?
            .parse::<u16>()
            .or(Err(CommandoError::InvalidEndpoint))?
    };
    Ok((host.to_owned(), port))
}

fn split_plain_host_port(address: &str) -> Result<(String, u16), CommandoError> {
    if address.matches(':').count() > 1 {
        return Err(CommandoError::InvalidEndpoint);
    }
    match address.rsplit_once(':') {
        Some((host, port)) => Ok((
            host.to_owned(),
            port.parse::<u16>()
                .or(Err(CommandoError::InvalidEndpoint))?,
        )),
        None => Ok((address.to_owned(), DEFAULT_COMMANDO_PORT)),
    }
}

fn is_valid_dns_name(host: &str) -> bool {
    !host.ends_with('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

