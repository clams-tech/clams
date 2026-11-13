#![doc = r" Read-only LND macaroon validation against the Clams method profiles."]
use base64::{Engine as _, engine::general_purpose::URL_SAFE};
use bitcoin::hex::DisplayHex;
use clams_source::lnd_rest::Request;
use libmacaroon::{Format, Macaroon};
use reqwest::header::HeaderValue;

mod authority;
mod error;
mod profile;
mod rejection;

use authority::require_read_only_authority;
pub use error::LndMacaroonError;
use error::MacaroonFailure;
pub use profile::LndReadProfile;
pub use rejection::{LndAuthorityError, LndMissingPermissions};

#[doc = r" A binary LND macaroon whose declared permissions are read-only and cover one"]
#[doc = r" sync profile's methods."]
#[doc = r""]
#[doc = r" This value intentionally has no `Debug`, `Clone`, serialization, or raw"]
#[doc = r" byte accessor. Parsing checks the signed identifier's declared authority;"]
#[doc = r" LND still authenticates the signature and caveats for every request."]
pub struct LndMacaroonCredential {
    header: HeaderValue,
    profile: LndReadProfile,
}

impl LndMacaroonCredential {
    #[doc = r" Inspect one bounded binary macaroon for the settlement-history profile."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects noncanonical encodings, write-capable permissions, and permissions"]
    #[doc = r" that do not cover `GetInfo`, `ListInvoices`, `ListPayments`, and"]
    #[doc = r" `ForwardingHistory`."]
    pub fn parse(bytes: &[u8]) -> Result<Self, LndMacaroonError> {
        Self::parse_for_profile(bytes, LndReadProfile::SettlementHistory)
    }

    #[doc = r" Inspect one bounded binary macaroon against one sync profile and"]
    #[doc = r" retain only its sensitive request-header representation."]
    #[doc = r""]
    #[doc = r" A read-only superset is accepted, such as LND's stock `readonly.macaroon`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects noncanonical encodings, any permission that is not provably"]
    #[doc = r" read-only, and permissions that miss one of the profile's methods. An"]
    #[doc = r" authority error names the missing permissions and the `lncli` command"]
    #[doc = r" that bakes a suitable macaroon, never credential content."]
    pub fn parse_for_profile(
        bytes: &[u8],
        profile: LndReadProfile,
    ) -> Result<Self, LndMacaroonError> {
        if bytes.is_empty() || bytes.len() > crate::MAX_LND_MACAROON_BYTES {
            return Err(LndMacaroonError::InvalidLength);
        }
        if bytes.first() != Some(&2) {
            return Err(LndMacaroonError::InvalidEncoding);
        }
        let macaroon = Macaroon::deserialize_binary(bytes).map_err(MacaroonFailure::Decode)?;
        require_canonical_outer(bytes, &macaroon)?;
        require_read_only_authority(macaroon.identifier(), profile)?;
        let mut header =
            HeaderValue::from_bytes(&lower_hex(bytes)).map_err(MacaroonFailure::Header)?;
        header.set_sensitive(true);
        Ok(Self { header, profile })
    }

    pub(crate) fn header_value(&self) -> HeaderValue {
        self.header.clone()
    }

    pub(crate) const fn permits_native(&self) -> bool {
        self.profile.includes_native()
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

#[doc = r" Whether the closed request requires the settlement-and-native credential"]
#[doc = r" profile rather than the settlement-only profile."]
pub(crate) const fn is_native_request(request: &Request) -> bool {
    matches!(
        request,
        Request::GetTransactions(_) | Request::ListChannels(_) | Request::ClosedChannels(_)
    )
}

