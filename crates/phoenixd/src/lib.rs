#![doc = r" Explicit, bounded, read-only Phoenixd HTTP fetch transport."]
#![doc = r""]
#![doc = r" This crate retains exact bounded response bytes but does not interpret them"]
#![doc = r" as accounting authority. Phoenixd's JSON payment totals are whole"]
#![doc = r" satoshis, so millisatoshi precision is lost. Call this synchronous"]
#![doc = r" client from a synchronous thread, never directly from an async executor."]

mod credential;
mod endpoint;
mod request;
mod transport;

pub use credential::AssertedLimitedAccessCredential;
pub use endpoint::{Endpoint, Limits, Trust};
pub use request::{PaymentPage, Request};
pub use transport::{Client, ClientAccess, Error, Response};

#[doc = r" Maximum retained response body compatible with the fetch envelope."]
pub const MAX_RESPONSE_BYTES: usize = 768 * 1024 - 16_384;
#[doc = r" Maximum accepted Phoenixd password length."]
pub const MAX_PASSWORD_BYTES: usize = 4096;
#[doc = r" Maximum explicit additional CA bundle length."]
pub const MAX_TLS_PEM_BYTES: usize = 64 * 1024;
#[doc = r" Maximum records requested in one payment-list call."]
pub const MAX_PAYMENT_PAGE_SIZE: u16 = 500;
#[doc = r" Maximum API-root input length, checked before URL parsing."]
pub const MAX_ENDPOINT_BYTES: usize = 8 * 1024;
#[doc = r" Maximum total time for one synchronous HTTP request."]
pub const MAX_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
