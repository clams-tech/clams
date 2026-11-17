#![doc = r" A plugin's license: which one a command needs, fetched once from the manifest's license server with the user's key, and stored unverified beside the plugin under `<plugins>/<id>/licenses/`."]

mod fetch;
mod fetched;
mod stored;
mod term;

pub use fetch::{
    LICENSE_PATH, LicenseFetchError, MAX_LICENSE_KEY_BYTES, MAX_LICENSE_RESPONSE_BYTES,
    fetch_license,
};
pub use fetched::{FetchedLicense, fetch_plugin_license};
pub use stored::{LICENSES_DIRECTORY, required_license, store_license, stored_license};
pub use term::LicenseTerm;
