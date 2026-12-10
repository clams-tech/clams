#![doc = r" Bounded blocking HTTP fetch mechanics shared by read-only transports."]
#![doc = r""]
#![doc = r" Each transport keeps its own request shape, credential, and public error"]
#![doc = r" type. This crate owns the parts that must stay identical: endpoint root"]
#![doc = r" validation, request and body bounds, deadline arithmetic, explicit TLS"]
#![doc = r" trust input, bounded DNS, the lazily built client cache, and bounded body"]
#![doc = r" retention. Call it from a synchronous thread, never directly from an async"]
#![doc = r" executor."]

mod deadline;
mod error;
mod fetcher;
mod ip_policy;
mod proxy;
mod redact;
mod root;
mod setup;
mod tls;

pub use deadline::{bounded_deadline, ensure_unexpired, remaining};
pub use error::{Error, Kind};
pub use fetcher::{BodyEncoding, CancelCheck, Fetcher, Reply, Response};
pub use ip_policy::{IpPolicy, is_public_ip, validate_ip};
pub use redact::{
    extract_header_secrets, extract_url_secrets, is_sensitive_header_name, scrub_secrets,
};
pub use root::{ApiRoot, Ceiling, Cleartext, Limits};
pub use setup::Setup;
pub use tls::{Tls, Trust, parse_pem_bundle};
