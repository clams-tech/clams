#![doc = r" Internal gRPC failure kinds and their mapping to public gRPC errors."]
use tonic::codegen::http::uri::InvalidUri;
use tonic::metadata::errors::InvalidMetadataValueBytes;

use super::types::GrpcError;
use crate::LndMacaroonError;

#[doc = r" Setup failures retained with their sources until they reduce to the redacted"]
#[doc = r" [`GrpcError`] at the public boundary."]
#[derive(Debug, thiserror::Error)]
pub(super) enum Failure {
    #[error("origin is not a URI")]
    Uri(#[source] InvalidUri),
    #[error("origin is not a URL")]
    Url(#[source] url::ParseError),
    #[error("channel endpoint was rejected")]
    Endpoint(#[source] tonic::transport::Error),
    #[error("channel TLS configuration was rejected")]
    TlsConfig(#[source] tonic::transport::Error),
    #[error("channel could not be opened")]
    Channel(#[source] tonic::transport::Error),
    #[error("macaroon was rejected")]
    Macaroon(#[source] LndMacaroonError),
    #[error("macaroon is not valid metadata")]
    Metadata(#[source] InvalidMetadataValueBytes),
}

impl From<Failure> for GrpcError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Uri(_) | Failure::Url(_) | Failure::Endpoint(_) => Self::InvalidEndpoint,
            Failure::TlsConfig(_) => Self::ClientSetup,
            Failure::Channel(_) => Self::ChannelSetup,
            Failure::Macaroon(_) | Failure::Metadata(_) => Self::InvalidMacaroon,
        }
    }
}
