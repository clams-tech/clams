#![doc = r" Explicit evidence that relates Bitcoin transaction data to logical wallets."]
#![doc = r""]
#![doc = r" This module deliberately does not infer that an unclaimed script is external."]
#![doc = r" An exclusion is authoritative only when a source explicitly asserts it for"]
#![doc = r" the logical wallet to which that source is mapped."]

mod identity;
pub use identity::{EvidenceRef, SourceId};
mod sources;
pub use sources::{OwnershipLimits, SourceWallet, WalletSources};
mod claims;
pub use claims::{
    OwnershipAssertion, OwnershipClaim, OwnershipResolution, OwnershipTarget, ResolvedOwnership,
};
mod index;
pub use index::OwnershipIndex;
mod resolution;
use resolution::resolve_claims;
mod errors;
pub use errors::OwnershipError;

