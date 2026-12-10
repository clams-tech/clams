#![doc = r" TLS trust configuration for HTTP clients."]
use std::fmt;

use reqwest::Certificate;
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, pem::PemObject},
};

use crate::Error;

#[doc = r" TLS trust configuration for a selected endpoint."]
#[non_exhaustive]
#[derive(Clone, Copy)]
pub enum Trust<'a> {
    #[doc = r" Use the platform-independent public roots bundled by reqwest."]
    WebPki,
    #[doc = r" Add one or more explicit PEM-encoded CA certificates."]
    AdditionalPem(&'a [u8]),
}

impl Trust<'_> {}

impl fmt::Debug for Trust<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WebPki => formatter.write_str("Trust::WebPki"),
            Self::AdditionalPem(bytes) => formatter
                .debug_tuple("Trust::AdditionalPem")
                .field(&format_args!("{} bytes", bytes.len()))
                .finish(),
        }
    }
}

#[doc = r" Validated TLS material applied when the HTTP client is built."]
#[non_exhaustive]
#[derive(Clone)]
pub enum Tls {
    #[doc = r" The bundled public roots only."]
    WebPki,
    #[doc = r" The bundled roots plus these validated additional roots."]
    AdditionalRoots(Vec<Certificate>),
    #[doc = r" A fully built client configuration owned by the transport."]
    Preconfigured(Box<ClientConfig>),
}

impl Tls {
    #[doc = r" Validate trust input; explicit roots extend the bundled roots."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty, oversized, malformed, or certificate-free bundle."]
    pub fn from_trust(trust: Trust<'_>, max_pem_bytes: usize) -> Result<Self, Error> {
        match trust {
            Trust::WebPki => Ok(Self::WebPki),
            Trust::AdditionalPem(pem) => additional_roots(pem, max_pem_bytes),
        }
    }
}

#[doc = r" Parse a bounded PEM certificate bundle."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects empty, oversized, malformed, or certificate-free bundles."]
pub fn parse_pem_bundle(
    pem: &[u8],
    max_pem_bytes: usize,
) -> Result<Vec<CertificateDer<'static>>, Error> {
    if pem.is_empty() || pem.len() > max_pem_bytes {
        return Err(Error::InvalidCertificateAuthority);
    }
    let certificates = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(Error::CertificateParse)?;
    if certificates.is_empty() {
        return Err(Error::InvalidCertificateAuthority);
    }
    Ok(certificates)
}

fn additional_roots(pem: &[u8], max_pem_bytes: usize) -> Result<Tls, Error> {
    let parsed = parse_pem_bundle(pem, max_pem_bytes)?;
    let mut roots = RootCertStore::empty();
    let mut certificates = Vec::with_capacity(parsed.len());
    for certificate in parsed {
        roots
            .add(certificate.clone())
            .map_err(Error::CertificateRejected)?;
        certificates
            .push(Certificate::from_der(certificate.as_ref()).map_err(Error::certificate_convert)?);
    }
    Ok(Tls::AdditionalRoots(certificates))
}
