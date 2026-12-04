#![doc = "Redacted Electrum configuration, transport and deadline failures."]

#[doc = r" Safe failure categories. Underlying I/O errors may contain secrets and are not retained."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[doc = r" Invalid Electrum endpoint."]
    #[error("invalid Electrum endpoint")]
    InvalidEndpoint,
    #[doc = "Onion TLS enrollment requires a configured SOCKS5 proxy."]
    #[error("Tor proxy required for this onion endpoint; run settings set --tor-proxy HOST:PORT")]
    TorProxyRequired,
    #[doc = r" Invalid resource bounds."]
    #[error("invalid Electrum request limits")]
    InvalidLimits,
    #[doc = r" TLS client could not be initialized."]
    #[error("Electrum TLS client initialization failed")]
    ClientSetup,
    #[doc = "The configured CA bundle cannot be used."]
    #[error("invalid --ca-file: supply a PEM-encoded root CA certificate")]
    InvalidCa,
    #[doc = "The server certificate did not authenticate the endpoint."]
    #[error(
        "TLS server certificate rejected; check the endpoint name, --ca-file or saved certificate"
    )]
    CertificateRejected,
    #[doc = r" Request or body transfer failed."]
    #[error("Electrum transport failed")]
    Transport,
    #[doc = r" Another operation currently owns the reusable connection."]
    #[error("Electrum client is busy")]
    Busy,
    #[doc = r" A panic poisoned the shared connection lock. The client no longer reuses that session."]
    #[error("Electrum connection lock is poisoned")]
    Poisoned,
    #[doc = r" The configured request deadline elapsed."]
    #[error("Electrum request timed out")]
    Timeout,
    #[doc = r" Response exceeded the configured body limit."]
    #[error("Electrum response exceeded its byte limit")]
    ResponseTooLarge,
}

impl Error {
    #[doc = r" Map a source error whose text may contain secrets to this category, retaining nothing."]
    pub(super) fn redacting<E>(self) -> impl FnOnce(E) -> Self {
        move |source| {
            drop(source);
            self
        }
    }
}
