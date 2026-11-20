#![doc = r" Plain or TLS TCP stream with per-call timeouts."]
use super::deadline_io::DeadlineIo;
use super::{Error, apply_timeouts, map_io};
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use rustls_pki_types::ServerName;
use std::{
    io::{self, Read, Write},
    sync::Arc,
    time::Instant,
};

pub(super) enum Stream {
    Plain(DeadlineIo),
    Tls(Box<StreamOwned<ClientConnection, DeadlineIo>>),
}

impl Stream {
    pub(super) fn from_io(
        stream: DeadlineIo,
        host: String,
        ssl: bool,
        tls: Option<&Arc<ClientConfig>>,
    ) -> Result<Self, Error> {
        if ssl {
            let config = tls.ok_or(Error::ClientSetup)?;
            let server_name =
                ServerName::try_from(host).map_err(Error::InvalidEndpoint.redacting())?;
            let connection = ClientConnection::new(Arc::clone(config), server_name)
                .map_err(Error::ClientSetup.redacting())?;
            Ok(Self::Tls(Box::new(StreamOwned::new(connection, stream))))
        } else {
            Ok(Self::Plain(stream))
        }
    }

    pub(super) fn presented_leaf(&mut self) -> Result<Vec<u8>, Error> {
        let Self::Tls(stream) = self else {
            return Err(Error::InvalidEndpoint);
        };
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|error| map_io(&error))?;
        stream
            .conn
            .peer_certificates()
            .and_then(|certificates| certificates.first())
            .map(|certificate| certificate.to_vec())
            .ok_or(Error::CertificateRejected)
    }

    pub(super) fn apply_timeouts(&self, deadline: Instant) -> Result<(), Error> {
        match self {
            Self::Plain(stream) => apply_timeouts(stream.get_ref(), deadline),
            Self::Tls(stream) => apply_timeouts(stream.get_ref().get_ref(), deadline),
        }
    }

    pub(super) fn set_deadline(&mut self, deadline: Instant) -> Result<(), Error> {
        let result = match self {
            Self::Plain(stream) => stream.set_deadline(deadline),
            Self::Tls(stream) => stream.get_mut().set_deadline(deadline),
        };
        result.map_err(|error| map_io(&error))
    }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buffer),
            Self::Tls(stream) => stream.read(buffer),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buffer),
            Self::Tls(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}
