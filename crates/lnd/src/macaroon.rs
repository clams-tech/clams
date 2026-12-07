#![doc = r" Read-only LND macaroon validation against the methods Clams requires."]
use base64::{Engine as _, engine::general_purpose::URL_SAFE};
use bitcoin::hex::DisplayHex;
use libmacaroon::{Format, Macaroon};
use reqwest::header::HeaderValue;

mod authority;
mod error;
mod methods;
mod rejection;

use authority::require_read_only_authority;
pub use error::LndMacaroonError;
use error::MacaroonFailure;
pub use methods::LndBakeMacaroonCommand;
pub use rejection::{LndAuthorityError, LndDisallowedPermission, LndMissingPermissions};

#[doc = r" A binary LND macaroon whose declared permissions are read-only and cover"]
#[doc = r" every method a Clams sync calls."]
#[doc = r""]
#[doc = r" This value intentionally has no `Debug`, `Clone`, serialization, or raw"]
#[doc = r" byte accessor. Parsing checks the signed identifier's declared authority;"]
#[doc = r" LND still authenticates the signature and caveats for every request."]
pub struct LndMacaroonCredential {
    header: HeaderValue,
}

impl LndMacaroonCredential {
    #[doc = r" Inspect one bounded binary macaroon and retain only its sensitive"]
    #[doc = r" request-header representation."]
    #[doc = r""]
    #[doc = r" A read-only superset is accepted, such as LND's stock `readonly.macaroon`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects noncanonical encodings, any permission that is not provably"]
    #[doc = r" read-only, and permissions that miss a required method. An authority error"]
    #[doc = r" names the missing permissions and the `lncli` command that bakes a suitable"]
    #[doc = r" macaroon, never credential content."]
    pub fn parse(bytes: &[u8]) -> Result<Self, LndMacaroonError> {
        if bytes.is_empty() || bytes.len() > crate::MAX_LND_MACAROON_BYTES {
            return Err(LndMacaroonError::InvalidLength);
        }
        if bytes.first() != Some(&2) {
            return Err(LndMacaroonError::InvalidEncoding);
        }
        let macaroon = Macaroon::deserialize_binary(bytes).map_err(MacaroonFailure::Decode)?;
        require_canonical_outer(bytes, &macaroon)?;
        require_read_only_authority(macaroon.identifier())?;
        let mut header =
            HeaderValue::from_bytes(&lower_hex(bytes)).map_err(MacaroonFailure::Header)?;
        header.set_sensitive(true);
        Ok(Self { header })
    }

    pub(crate) fn header_value(&self) -> HeaderValue {
        self.header.clone()
    }
}

fn require_canonical_outer(bytes: &[u8], macaroon: &Macaroon) -> Result<(), LndMacaroonError> {
    let encoded = macaroon
        .serialize(Format::V2)
        .map_err(MacaroonFailure::Reencode)?;
    let canonical = URL_SAFE.decode(encoded).map_err(MacaroonFailure::Base64)?;
    if canonical != bytes {
        return Err(LndMacaroonError::InvalidEncoding);
    }
    Ok(())
}

pub(crate) fn lower_hex(bytes: &[u8]) -> Vec<u8> {
    bytes.to_lower_hex_string().into_bytes()
}

