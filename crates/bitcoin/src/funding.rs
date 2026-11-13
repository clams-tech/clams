#![doc = r" Bounded interpretation of caller-supplied channel opening economic evidence."]
#![doc = r""]
#![doc = r" Validation binds asserted terms to the exact sorted-key P2WSH output. It does"]
#![doc = r" not authenticate peers, signatures, chain inclusion, or protocol negotiation."]
mod interpret;
mod types;

pub use interpret::interpret_channel_funding;
pub use types::*;
