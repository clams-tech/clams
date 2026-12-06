#![doc = r" Bounded interpretation of application runtime credential files."]
#![doc = r""]
#![doc = r" These decoders validate local input only. They do not establish transport,"]
#![doc = r" profile, network, accounting, or remote authority. Callers remain responsible"]
#![doc = r" for binding the returned material to the selected connection and operation."]

use std::{error::Error, fmt};

use serde::{Deserialize, Serialize};

use super::{LncPairingCredentials, MAX_CORE_LN_RUNE_BYTES, NwcConnectionError};

#[doc = r" Maximum raw byte length of a Core Lightning rune file, including one optional"]
#[doc = r" final LF or CRLF."]
pub const MAX_CORE_LN_RUNE_FILE_BYTES: usize = MAX_CORE_LN_RUNE_BYTES.saturating_add(2);

#[doc = r" Maximum raw byte length of an NWC client secret file, including one optional"]
#[doc = r" final LF."]
pub const MAX_NWC_CLIENT_SECRET_FILE_BYTES: usize = 65;

#[doc = r" Maximum raw byte length of an NWC pairing-string file."]
pub const MAX_NWC_PAIRING_FILE_BYTES: usize = 16 * 1024;

#[doc = r" Maximum raw byte length of a Phoenixd password file before trimming."]
pub const MAX_PHOENIXD_PASSWORD_FILE_BYTES: usize = clams_phoenixd::MAX_PASSWORD_BYTES * 2;

#[doc = r" Maximum raw byte length of an LNC pairing JSON file."]
pub const MAX_LNC_PAIRING_FILE_BYTES: usize = 65_536;

#[doc = r" A runtime-only token returned by a successful bounded decoder."]
#[doc = r""]
#[doc = r" The value is deliberately neither cloneable nor formattable. A caller that"]
#[doc = r" needs an owned string can consume it without making another secret copy."]
pub struct RuntimeToken(String);

impl RuntimeToken {
    #[doc = r" Consume the token into the string expected by an existing runtime API."]
    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

#[doc = r" Safe failures from local runtime material decoding."]
#[doc = r""]
#[doc = r" The variants retain no input bytes, file paths, or parser diagnostics."]
#[non_exhaustive]
#[derive(Debug)]
pub enum RuntimeMaterialError {
    #[doc = r" The supplied raw file bytes exceed the decoder's fixed bound."]
    InputTooLarge {
        #[doc = r" A fixed non-secret label for the file kind."]
        kind: &'static str,
        #[doc = r" The inclusive raw input byte bound."]
        maximum: usize,
    },
    #[doc = r" The rune is empty or outside the owning rune bound."]
    RuneEmptyOrTooLong,
    #[doc = r" The rune contains a line break before its optional final terminator."]
    RuneLineBreak,
    #[doc = r" The rune is not valid UTF-8."]
    RuneUtf8(std::str::Utf8Error),
    #[doc = r" The NWC secret file is not valid UTF-8."]
    NwcUtf8(std::str::Utf8Error),
    #[doc = r" The NWC secret is not exactly 64 ASCII hexadecimal characters with at"]
    #[doc = r" most one optional final LF."]
    NwcShape,
    #[doc = r" The existing NWC credential owner rejected the scalar."]
    NwcCredential(NwcConnectionError),
    #[doc = r" The Phoenixd password file is not valid UTF-8."]
    PasswordUtf8(std::str::Utf8Error),
    #[doc = r" The trimmed Phoenixd password is empty or exceeds its owning bound."]
    PasswordEmptyOrTooLong,
    #[doc = r" The LNC pairing file does not match the existing JSON shape."]
    PairingJson(serde_json::error::Category),
    #[doc = r" The existing LNC credential owner rejected the pairing fields."]
    PairingCredential(clams_lnd::grpc::GrpcError),
}

impl fmt::Display for RuntimeMaterialError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge { kind, maximum } => {
                write!(formatter, "runtime {kind} input exceeds {maximum} bytes")
            }
            Self::RuneEmptyOrTooLong => {
                formatter.write_str("Core Lightning rune file must contain one bounded token")
            }
            Self::RuneLineBreak => formatter.write_str(
                "Core Lightning rune file must contain one token and an optional final newline",
            ),
            Self::RuneUtf8(_) => {
                formatter.write_str("Core Lightning rune file must contain a UTF-8 token")
            }
            Self::NwcUtf8(_) => {
                formatter.write_str("NWC client secret file must be UTF-8 hexadecimal")
            }
            Self::NwcShape => formatter.write_str(
                "NWC client secret file must contain 64 hexadecimal characters and at most one final newline",
            ),
            Self::NwcCredential(error) => fmt::Display::fmt(error, formatter),
            Self::PasswordUtf8(_) => {
                formatter.write_str("Phoenixd limited-access password file must be UTF-8")
            }
            Self::PasswordEmptyOrTooLong => formatter.write_str(
                "Phoenixd password file must contain one bounded limited-access password",
            ),
            Self::PairingJson(_) => formatter.write_str("invalid LNC pairing JSON"),
            Self::PairingCredential(error) => fmt::Display::fmt(error, formatter),
        }
    }
}

impl Error for RuntimeMaterialError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::NwcCredential(error) => Some(error),
            Self::PairingCredential(error) => Some(error),
            Self::RuneUtf8(error) | Self::NwcUtf8(error) | Self::PasswordUtf8(error) => Some(error),
            Self::InputTooLarge { .. }
            | Self::RuneEmptyOrTooLong
            | Self::RuneLineBreak
            | Self::NwcShape
            | Self::PasswordEmptyOrTooLong
            | Self::PairingJson(_) => None,
        }
    }
}

#[doc = r" Decode one bounded Core Lightning rune file."]
#[doc = r""]
#[doc = r" At most one final LF or CRLF is removed. Spaces are preserved; an empty,"]
#[doc = r" oversized, multiline, or non-UTF-8 token is rejected in the same order as"]
#[doc = r" the existing CLI boundary."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a decoding error when the input exceeds the byte bound or fails the"]
#[doc = r" existing rune format checks."]
pub fn decode_core_ln_rune(bytes: &[u8]) -> Result<RuntimeToken, RuntimeMaterialError> {
    check_size(bytes, "Core Lightning rune", MAX_CORE_LN_RUNE_FILE_BYTES)?;
    let token = bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes);
    if token.is_empty() || token.len() > MAX_CORE_LN_RUNE_BYTES {
        return Err(RuntimeMaterialError::RuneEmptyOrTooLong);
    }
    if token.contains(&b'\r') || token.contains(&b'\n') {
        return Err(RuntimeMaterialError::RuneLineBreak);
    }
    let token = std::str::from_utf8(token).map_err(RuntimeMaterialError::RuneUtf8)?;
    Ok(RuntimeToken(token.to_owned()))
}

#[doc = r" Decode and validate one bounded NWC client secret file."]
#[doc = r""]
#[doc = r" The raw input may contain exactly one final LF. The returned token preserves"]
#[doc = r" the accepted hexadecimal spelling; scalar validation remains owned by the"]
#[doc = r" existing NWC credential parser."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a decoding error when the input exceeds the byte bound, fails the"]
#[doc = r" file shape checks, or is rejected by the existing scalar owner."]
pub fn decode_nwc_client_secret(bytes: &[u8]) -> Result<RuntimeToken, RuntimeMaterialError> {
    check_size(bytes, "NWC client secret", MAX_NWC_CLIENT_SECRET_FILE_BYTES)?;
    let text = std::str::from_utf8(bytes).map_err(RuntimeMaterialError::NwcUtf8)?;
    let secret = text.strip_suffix('\n').unwrap_or(text);
    if secret.len() != 64 || secret.bytes().any(|byte| !byte.is_ascii_hexdigit()) {
        return Err(RuntimeMaterialError::NwcShape);
    }
    super::derive_nwc_client_pubkey(secret).map_err(RuntimeMaterialError::NwcCredential)?;
    Ok(RuntimeToken(secret.to_owned()))
}

#[doc = r" Decode one bounded Phoenixd password file."]
#[doc = r""]
#[doc = r" Unicode whitespace is trimmed at the edges only. Internal whitespace remains"]
#[doc = r" part of the password, matching the existing CLI parser."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a decoding error when the input exceeds the raw byte bound, is not"]
#[doc = r" UTF-8, or produces an empty or oversized trimmed password."]
pub fn decode_phoenixd_password(bytes: &[u8]) -> Result<RuntimeToken, RuntimeMaterialError> {
    check_size(bytes, "Phoenixd password", MAX_PHOENIXD_PASSWORD_FILE_BYTES)?;
    let text = std::str::from_utf8(bytes).map_err(RuntimeMaterialError::PasswordUtf8)?;
    let password = text.trim();
    if password.is_empty() || password.len() > clams_phoenixd::MAX_PASSWORD_BYTES {
        return Err(RuntimeMaterialError::PasswordEmptyOrTooLong);
    }
    Ok(RuntimeToken(password.to_owned()))
}

#[doc = r" Decode one bounded LNC pairing JSON file through the existing typed"]
#[doc = r" credential constructor."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a decoding error when the input exceeds the byte bound, does not"]
#[doc = r" match the existing JSON shape, or is rejected by the LNC credential owner."]
pub fn decode_lnc_pairing_file(
    bytes: &[u8],
) -> Result<LncPairingCredentials, RuntimeMaterialError> {
    check_size(bytes, "LNC pairing", MAX_LNC_PAIRING_FILE_BYTES)?;
    let file: PairingFile = serde_json::from_slice(bytes)
        .map_err(|parse_error| RuntimeMaterialError::PairingJson(parse_error.classify()))?;
    LncPairingCredentials::new(
        &file.server_host,
        file.pairing_phrase,
        file.local_key,
        file.remote_key,
    )
    .map_err(RuntimeMaterialError::PairingCredential)
}

pub(crate) fn normalize_lnc_pairing_file(bytes: &[u8]) -> Result<Vec<u8>, RuntimeMaterialError> {
    check_size(bytes, "LNC pairing", MAX_LNC_PAIRING_FILE_BYTES)?;
    let mut file: PairingFile = serde_json::from_slice(bytes)
        .map_err(|parse_error| RuntimeMaterialError::PairingJson(parse_error.classify()))?;
    let generated = file.local_key.trim().is_empty();
    if generated {
        file.local_key = generate_lnc_local_key()?;
    }
    drop(
        LncPairingCredentials::new(
            &file.server_host,
            file.pairing_phrase.clone(),
            file.local_key.clone(),
            file.remote_key.clone(),
        )
        .map_err(RuntimeMaterialError::PairingCredential)?,
    );
    if !generated {
        return Ok(bytes.to_vec());
    }
    let encoded = serde_json::to_vec(&file)
        .map_err(|error| RuntimeMaterialError::PairingJson(error.classify()))?;
    check_size(&encoded, "LNC pairing", MAX_LNC_PAIRING_FILE_BYTES)?;
    Ok(encoded)
}

fn generate_lnc_local_key() -> Result<String, RuntimeMaterialError> {
    use bitcoin::hex::DisplayHex as _;
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    hasher.update(uuid::Uuid::new_v4().into_bytes());
    hasher.update(uuid::Uuid::new_v4().into_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    match bitcoin::secp256k1::SecretKey::from_slice(&digest) {
        Ok(secret) => Ok(secret.secret_bytes().as_hex().to_string()),
        Err(source) => {
            tracing::warn!(
                error = crate::logging::as_error(&source),
                "generated LNC local key digest fell outside secp256k1 order"
            );
            Err(RuntimeMaterialError::PairingCredential(
                clams_lnd::grpc::GrpcError::InvalidLncCredentials,
            ))
        }
    }
}

pub(crate) fn retain_lnc_pairing_peer(
    bytes: &[u8],
    peer: bitcoin::secp256k1::PublicKey,
) -> Result<Vec<u8>, RuntimeMaterialError> {
    check_size(bytes, "LNC pairing", MAX_LNC_PAIRING_FILE_BYTES)?;
    let mut file: PairingFile = serde_json::from_slice(bytes)
        .map_err(|error| RuntimeMaterialError::PairingJson(error.classify()))?;
    file.remote_key = peer.to_string();
    let encoded = serde_json::to_vec(&file)
        .map_err(|error| RuntimeMaterialError::PairingJson(error.classify()))?;
    check_size(&encoded, "LNC pairing", MAX_LNC_PAIRING_FILE_BYTES)?;
    Ok(encoded)
}

const fn check_size(
    bytes: &[u8],
    kind: &'static str,
    maximum: usize,
) -> Result<(), RuntimeMaterialError> {
    if bytes.len() > maximum {
        return Err(RuntimeMaterialError::InputTooLarge { kind, maximum });
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PairingFile {
    server_host: String,
    pairing_phrase: String,
    #[serde(default)]
    local_key: String,
    #[serde(default)]
    remote_key: String,
}

