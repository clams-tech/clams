#![doc = r" Framed Electrum request and response exchange over a deadline-bound stream."]
mod deadline_io;
mod socks;
mod stream;

use super::{Error, Limits};
#[cfg(feature = "liquid")]
use clams_source::liquid_electrum::DecodeError;
use rustls::ClientConfig;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};
use stream::Stream;
use url::Url;

#[derive(Clone, Copy)]
pub(super) enum FramePolicy {
    Bitcoin,
    #[cfg(feature = "liquid")]
    Liquid {
        expected_id: u64,
    },
}

impl FramePolicy {
    fn classify(self, frame: &[u8], max_response_bytes: usize) -> FrameAction {
        match self {
            Self::Bitcoin => {
                if clams_source::electrum::is_notification(frame, max_response_bytes) {
                    FrameAction::Skip
                } else {
                    FrameAction::Retain {
                        connection_reusable: true,
                    }
                }
            }
            #[cfg(feature = "liquid")]
            Self::Liquid { expected_id } => {
                match clams_source::liquid_electrum::classify_frame(
                    frame,
                    expected_id,
                    max_response_bytes,
                ) {
                    Ok(clams_source::liquid_electrum::FrameKind::Notification) => FrameAction::Skip,
                    Ok(clams_source::liquid_electrum::FrameKind::Response) => FrameAction::Retain {
                        connection_reusable: true,
                    },
                    Err(
                        DecodeError::PayloadTooLarge
                        | DecodeError::TransactionTooLarge
                        | DecodeError::HeaderTooLarge
                        | DecodeError::HistoryTooLarge
                        | DecodeError::InvalidJson(_)
                        | DecodeError::InvalidField(_)
                        | DecodeError::InvalidConsensus(_)
                        | DecodeError::ResponseIdMismatch
                        | DecodeError::UnexpectedNotification
                        | DecodeError::RpcError,
                    ) => FrameAction::Retain {
                        connection_reusable: false,
                    },
                }
            }
        }
    }
}

enum FrameAction {
    Skip,
    Retain { connection_reusable: bool },
}

pub(super) struct Exchange {
    pub(super) bodies: Vec<Vec<u8>>,
    pub(super) connection_reusable: bool,
}

pub(super) struct Connection {
    stream: Stream,
    leftover: Vec<u8>,
}

impl Connection {
    pub(super) fn open(
        endpoint: &str,
        tls: Option<&Arc<ClientConfig>>,
        proxy: Option<&clams_source::proxy::TorProxy>,
        deadline: Instant,
    ) -> Result<Self, Error> {
        let (host, port, ssl) = split_endpoint(endpoint)?;
        let proxy = select_proxy(&host, proxy)?;
        let socket = if let Some(proxy) = proxy {
            connect_socket(&proxy.host(), proxy.port(), deadline)?
        } else {
            connect_socket(&host, port, deadline)?
        };
        let mut socket = deadline_io::DeadlineIo::new(socket, deadline);
        if proxy.is_some() {
            socks::connect(&mut socket, &host, port)?;
        }
        let stream = Stream::from_io(socket, host, ssl, tls)?;
        ensure_unexpired(deadline)?;
        Ok(Self {
            stream,
            leftover: Vec::new(),
        })
    }

    pub(super) fn presented_leaf(
        endpoint: &str,
        config: &Arc<ClientConfig>,
        proxy: Option<&clams_source::proxy::TorProxy>,
        deadline: Instant,
    ) -> Result<Vec<u8>, Error> {
        let (host, _, ssl) = split_endpoint(endpoint)?;
        if !ssl {
            return Err(Error::InvalidEndpoint);
        }
        let proxy = select_proxy(&host, proxy)?;
        let mut connection = Self::open(endpoint, Some(config), proxy, deadline)?;
        let leaf = connection.stream.presented_leaf()?;
        ensure_unexpired(deadline)?;
        Ok(leaf)
    }

    pub(super) fn round_trip_many(
        &mut self,
        payloads: &[Vec<u8>],
        limits: Limits,
        deadline: Instant,
        frame_policy: FramePolicy,
    ) -> Result<Exchange, Error> {
        ensure_unexpired(deadline)?;
        self.stream.apply_timeouts(deadline)?;
        self.stream.set_deadline(deadline)?;
        write_payloads(&mut self.stream, payloads)?;
        ensure_unexpired(deadline)?;
        read_responses(
            &mut self.stream,
            &mut self.leftover,
            payloads.len(),
            limits.max_response_bytes,
            deadline,
            frame_policy,
        )
    }
}

fn connect_socket(host: &str, port: u16, deadline: Instant) -> Result<TcpStream, Error> {
    let addresses = clams_dns::resolve_all(host, port, deadline).map_err(map_dns_error)?;
    connect_addresses(&addresses, deadline)
}

fn connect_addresses(addresses: &[SocketAddr], deadline: Instant) -> Result<TcpStream, Error> {
    let mut last_error = Error::Transport;
    for address in addresses {
        let connect_timeout = remaining(deadline)?;
        match TcpStream::connect_timeout(address, connect_timeout) {
            Ok(stream) => {
                stream.set_nodelay(true).map_err(|error| map_io(&error))?;
                apply_timeouts(&stream, deadline)?;
                return Ok(stream);
            }
            Err(error) => {
                last_error = map_io(&error);
                if last_error == Error::Timeout {
                    return Err(Error::Timeout);
                }
            }
        }
    }
    ensure_unexpired(deadline)?;
    Err(last_error)
}

fn write_payloads(stream: &mut impl Write, payloads: &[Vec<u8>]) -> Result<(), Error> {
    for payload in payloads {
        stream.write_all(payload).map_err(|error| map_io(&error))?;
    }
    stream.flush().map_err(|error| map_io(&error))
}

fn read_responses(
    stream: &mut Stream,
    leftover: &mut Vec<u8>,
    response_count: usize,
    max_response_bytes: usize,
    deadline: Instant,
    frame_policy: FramePolicy,
) -> Result<Exchange, Error> {
    let mut bodies = Vec::with_capacity(response_count);
    let mut connection_reusable = true;
    while bodies.len() < response_count {
        let line = read_line(stream, leftover, max_response_bytes, deadline)?;
        ensure_unexpired(deadline)?;
        match frame_policy.classify(&line, max_response_bytes) {
            FrameAction::Skip => {}
            FrameAction::Retain {
                connection_reusable: reusable,
            } => {
                connection_reusable &= reusable;
                bodies.push(line);
            }
        }
    }
    ensure_unexpired(deadline)?;
    Ok(Exchange {
        bodies,
        connection_reusable,
    })
}

fn read_line(
    stream: &mut impl Read,
    leftover: &mut Vec<u8>,
    max_response_bytes: usize,
    deadline: Instant,
) -> Result<Vec<u8>, Error> {
    let mut body = std::mem::take(leftover);
    if let Some(line) = take_line(&mut body, leftover, max_response_bytes)? {
        ensure_unexpired(deadline)?;
        return Ok(line);
    }
    read_until_line(stream, body, leftover, max_response_bytes, deadline)
}

fn read_until_line(
    stream: &mut impl Read,
    mut body: Vec<u8>,
    leftover: &mut Vec<u8>,
    max_response_bytes: usize,
    deadline: Instant,
) -> Result<Vec<u8>, Error> {
    let mut buffer = [0_u8; 8192];
    loop {
        ensure_unexpired(deadline)?;
        let read = stream.read(&mut buffer).map_err(|error| map_io(&error))?;
        if read == 0 {
            return Err(Error::Transport);
        }
        let received = buffer.get(..read).ok_or(Error::Transport)?;
        body.extend_from_slice(received);
        if let Some(line) = take_line(&mut body, leftover, max_response_bytes)? {
            ensure_unexpired(deadline)?;
            return Ok(line);
        }
        if body.len() > max_response_bytes {
            return Err(Error::ResponseTooLarge);
        }
    }
}

fn take_line(
    body: &mut Vec<u8>,
    leftover: &mut Vec<u8>,
    max_response_bytes: usize,
) -> Result<Option<Vec<u8>>, Error> {
    let Some(pos) = body.iter().position(|byte| *byte == b'\n') else {
        return Ok(None);
    };
    if pos > max_response_bytes {
        return Err(Error::ResponseTooLarge);
    }
    let after_line = pos.checked_add(1).ok_or(Error::Transport)?;
    let remaining = body.get(after_line..).ok_or(Error::Transport)?;
    leftover.extend_from_slice(remaining);
    body.truncate(pos);
    Ok(Some(std::mem::take(body)))
}

fn split_endpoint(value: &str) -> Result<(String, u16, bool), Error> {
    let url = Url::parse(value).map_err(Error::InvalidEndpoint.redacting())?;
    let host = match url.host().ok_or(Error::InvalidEndpoint)? {
        url::Host::Domain(domain) => domain.to_owned(),
        url::Host::Ipv4(address) => address.to_string(),
        url::Host::Ipv6(address) => address.to_string(),
    };
    let port = url.port_or_known_default().ok_or(Error::InvalidEndpoint)?;
    Ok((host, port, matches!(url.scheme(), "ssl" | "https")))
}

fn select_proxy<'a>(
    host: &str,
    proxy: Option<&'a clams_source::proxy::TorProxy>,
) -> Result<Option<&'a clams_source::proxy::TorProxy>, Error> {
    if clams_source::proxy::is_onion(host.trim_end_matches('.')) {
        Ok(Some(proxy.ok_or(Error::TorProxyRequired)?))
    } else {
        Ok(None)
    }
}

const fn map_dns_error(error: clams_dns::Error) -> Error {
    match error {
        clams_dns::Error::Expired => Error::Timeout,
        clams_dns::Error::OnionAddressBlocked => Error::TorProxyRequired,
        clams_dns::Error::InvalidInput
        | clams_dns::Error::Busy
        | clams_dns::Error::TooManyAddresses
        | clams_dns::Error::Startup
        | clams_dns::Error::Lookup
        | clams_dns::Error::Unavailable
        | _ => Error::Transport,
    }
}

fn remaining(deadline: Instant) -> Result<Duration, Error> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|value| !value.is_zero())
        .ok_or(Error::Timeout)
}

fn ensure_unexpired(deadline: Instant) -> Result<(), Error> {
    remaining(deadline).map(|_| ())
}

fn apply_timeouts(stream: &TcpStream, deadline: Instant) -> Result<(), Error> {
    let remaining = remaining(deadline)?;
    stream
        .set_read_timeout(Some(remaining))
        .map_err(|error| map_io(&error))?;
    stream
        .set_write_timeout(Some(remaining))
        .map_err(|error| map_io(&error))?;
    Ok(())
}

fn map_io(error: &std::io::Error) -> Error {
    if error.kind() == std::io::ErrorKind::TimedOut
        || error.kind() == std::io::ErrorKind::WouldBlock
    {
        Error::Timeout
    } else if matches!(
        error
            .get_ref()
            .and_then(|source| source.downcast_ref::<rustls::Error>()),
        Some(rustls::Error::InvalidCertificate(_))
    ) {
        Error::CertificateRejected
    } else {
        Error::Transport
    }
}

