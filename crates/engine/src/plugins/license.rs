#![doc = r" A plugin's license: which one a command needs, fetched once from the manifest's license server with the user's key or browser login, stored unverified beside the plugin under `<plugins>/<id>/licenses/`, and inspected for status display."]

mod claims;
mod fetch;
mod fetched;
mod login;
mod stored;
mod term;

pub use claims::{LicenseClaims, LicenseValidity, parse_license_claims};
pub use fetch::{
    LICENSE_PATH, LicenseFetchError, MAX_LICENSE_KEY_BYTES, MAX_LICENSE_RESPONSE_BYTES,
    fetch_license,
};
pub use fetched::{FetchedLicense, fetch_plugin_license};
pub use login::{
    LICENSE_LOGIN_POLL_PATH, LICENSE_LOGIN_START_PATH, LicenseLoginStart, begin_license_login,
    poll_license_login,
};
pub use stored::{
    LICENSES_DIRECTORY, StoredLicenseInfo, list_stored_licenses, required_license, store_license,
    stored_license,
};
pub use term::LicenseTerm;
