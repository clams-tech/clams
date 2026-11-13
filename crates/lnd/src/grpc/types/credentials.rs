#![doc = r" LNC pairing credentials with validation, redaction and pairing commitment."]
use std::fmt;

use crate::{
    LndMacaroonCredential, LndMacaroonError, LndReadProfile, MAX_LND_MACAROON_BYTES,
    macaroon::lower_hex,
};
use lnd_rs::transport::mailbox::MailboxTransport;
use reqwest::Url;
use tonic::metadata::{AsciiMetadataKey, AsciiMetadataValue};

use super::GrpcError;
use crate::grpc::failure::Failure;

#[doc = " gRPC metadata key carrying the hex-encoded binary macaroon."]
const MACAROON_KEY: &str = "macaroon";

const MAX_LNC_CREDENTIAL_FIELD_BYTES: usize = 4096;

#[doc = " Runtime-only LNC pairing material. It has no formatting or serialization"]
#[doc = " implementation, and its fields are never included in diagnostics."]
pub struct LncPairingCredentials {
    pub(crate) server_host: String,
    pub(crate) pairing_phrase: String,
    pub(crate) local_key: String,
    pub(crate) remote_key: String,
    pairing_commitment: [u8; 32],
}

impl LncPairingCredentials {
    #[doc = " Construct runtime LNC credentials from one bounded pairing export."]
    #[doc = ""]
    #[doc = " The mailbox host is an explicit `host:port` authority. The pinned"]
    #[doc = " transport's parsers validate the pairing phrase and both keys here;"]
    #[doc = " the local private key is required, while an empty remote key selects XX."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects an invalid host or empty/oversized pairing fields."]
    pub fn new(
        server_host: &str,
        pairing_phrase: String,
        local_key: String,
        remote_key: String,
    ) -> Result<Self, GrpcError> {
        let server_host = canonical_lnc_server_host(server_host)?;
        if pairing_phrase.is_empty()
            || pairing_phrase.len() > MAX_LNC_CREDENTIAL_FIELD_BYTES
            || local_key.is_empty()
            || local_key.len() > MAX_LNC_CREDENTIAL_FIELD_BYTES
            || remote_key.len() > MAX_LNC_CREDENTIAL_FIELD_BYTES
        {
            return Err(GrpcError::InvalidLncCredentials);
        }
        MailboxTransport::validate_pairing_material(&pairing_phrase, &local_key, &remote_key)
            .or(Err(GrpcError::InvalidLncCredentials))?;
        let pairing_commitment = MailboxTransport::pairing_commitment(
            &server_host,
            &pairing_phrase,
            &local_key,
            &remote_key,
        )
        .or(Err(GrpcError::InvalidLncCredentials))?;
        Ok(Self {
            server_host,
            pairing_phrase,
            local_key,
            remote_key,
            pairing_commitment,
        })
    }

    #[doc = " Validates a canonical mailbox authority without retaining its value."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects URLs, credentials, missing ports, paths and malformed hosts."]
    pub fn validate_server_host(value: &str) -> Result<(), GrpcError> {
        canonical_lnc_server_host(value).map(|_| ())
    }

    #[doc = " Stable commitment to canonical mailbox authority and parsed pairing material."]
    #[doc = ""]
    #[doc = " The digest binds a run to the selected pairing without retaining a"]
    #[doc = " formatted pairing export in durable configuration or diagnostics."]
    #[must_use]
    pub const fn pairing_commitment(&self) -> [u8; 32] {
        self.pairing_commitment
    }
}

pub(crate) fn canonical_lnc_server_host(value: &str) -> Result<String, GrpcError> {
    validate_lnc_server_host_input(value)?;
    let url = Url::parse(&format!("https://{value}")).map_err(Failure::Url)?;
    let explicit_port = lnc_server_host_port(value);
    validate_lnc_server_url_authority(&url, explicit_port)?;
    let host = url.host().ok_or(GrpcError::InvalidEndpoint)?;
    Ok(format!(
        "{host}:{}",
        explicit_port.ok_or(GrpcError::InvalidEndpoint)?
    ))
}

fn validate_lnc_server_host_input(value: &str) -> Result<(), GrpcError> {
    if value.is_empty()
        || value.len() > MAX_LNC_SERVER_HOST_BYTES
        || value.contains("://")
        || value.contains('/')
        || value.contains('@')
        || value.contains('?')
        || value.contains('#')
        || value.chars().any(char::is_whitespace)
    {
        return Err(GrpcError::InvalidEndpoint);
    }
    Ok(())
}

fn lnc_server_host_port(value: &str) -> Option<u16> {
    let (_, port) = value.rsplit_once(':')?;
    if port.is_empty() {
        return None;
    }
    port.bytes()
        .try_fold(0_u16, |total, digit| {
            if digit.is_ascii_digit() {
                total
                    .checked_mul(10)?
                    .checked_add(u16::from(digit.checked_sub(b'0')?))
            } else {
                None
            }
        })
        .filter(|port| *port != 0)
}

fn validate_lnc_server_url_authority(
    url: &Url,
    explicit_port: Option<u16>,
) -> Result<(), GrpcError> {
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
        || url.host().is_none()
        || explicit_port.is_none()
        || url.port_or_known_default() != explicit_port
    {
        return Err(GrpcError::InvalidEndpoint);
    }
    Ok(())
}

impl fmt::Debug for LncPairingCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LncPairingCredentials([redacted])")
    }
}

const MAX_LNC_SERVER_HOST_BYTES: usize = 320;

#[doc = " A bounded binary LND macaroon retained only as redacted request metadata."]
#[derive(Clone)]
pub struct GrpcMacaroon {
    key: AsciiMetadataKey,
    value: AsciiMetadataValue,
    native: bool,
}

impl GrpcMacaroon {
    #[doc = " Inspect one bounded binary macaroon for the settlement-history profile."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects what [`GrpcMacaroon::parse_for_profile`] rejects for"]
    #[doc = " [`LndReadProfile::SettlementHistory`]."]
    pub fn parse(bytes: &[u8]) -> Result<Self, GrpcError> {
        Self::parse_for_profile(bytes, LndReadProfile::SettlementHistory)
    }

    #[doc = " Inspect one bounded binary macaroon against one sync profile and"]
    #[doc = " retain only its metadata form."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns [`GrpcError::MacaroonAuthority`] for a well-formed macaroon that is"]
    #[doc = " not read-only or misses a profile method, and [`GrpcError::InvalidMacaroon`]"]
    #[doc = " for malformed or oversized bytes."]
    pub fn parse_for_profile(bytes: &[u8], profile: LndReadProfile) -> Result<Self, GrpcError> {
        if bytes.is_empty() || bytes.len() > MAX_LND_MACAROON_BYTES {
            return Err(GrpcError::InvalidMacaroon);
        }
        match LndMacaroonCredential::parse_for_profile(bytes, profile) {
            Ok(_) => {}
            Err(LndMacaroonError::Authority(authority)) => {
                return Err(GrpcError::MacaroonAuthority(authority));
            }
            Err(malformed) => return Err(Failure::Macaroon(malformed).into()),
        }
        let key = AsciiMetadataKey::from_static(MACAROON_KEY);
        let value = AsciiMetadataValue::try_from(lower_hex(bytes)).map_err(Failure::Metadata)?;
        Ok(Self {
            key,
            value,
            native: profile.includes_native(),
        })
    }

    #[doc = " Whether the credential permits transaction and channel reads."]
    #[must_use]
    pub const fn permits_native(&self) -> bool {
        self.native
    }

    pub(crate) fn metadata(&self) -> (AsciiMetadataKey, AsciiMetadataValue) {
        (self.key.clone(), self.value.clone())
    }
}

impl fmt::Debug for GrpcMacaroon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GrpcMacaroon([redacted])")
    }
}
