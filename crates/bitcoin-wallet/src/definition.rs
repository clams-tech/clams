#![doc = r" Validated, deterministic wallet definitions."]

mod identity;
use identity::member_id;
pub use identity::{DerivedScript, MemberId};
mod bounds;
use bounds::check_encoded_len;
pub use bounds::{DefinitionLimits, DerivationRange};
mod xpub;
pub use xpub::{ParsedXpub, ScriptType, XpubSpec, XpubWildcard};
mod members;
pub use members::WalletMember;
mod derivation;
mod watch;
pub use watch::{WatchIdentity, WatchKind};
mod wallet;
pub use wallet::WalletDefinition;
mod shape;
pub use shape::{DescriptorPaths, DescriptorShape};
mod errors;
pub use errors::{DefinitionError, NetworkKind};
mod descriptors;
use descriptors::{
    abbreviate_bip329_origin, descriptor_expansion_count, expand_descriptor,
    validate_descriptor_network_and_derivation,
};

