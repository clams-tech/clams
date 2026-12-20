#![doc = r" Errors."]

use super::MemberId;
use thiserror::Error;

#[doc = r" Coarse Bitcoin network class (main network vs any test network)."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NetworkKind {
    #[doc = r" Bitcoin mainnet."]
    Main,
    #[doc = r" Testnet, testnet4, signet, or regtest."]
    Test,
}

impl From<bitcoin::NetworkKind> for NetworkKind {
    fn from(kind: bitcoin::NetworkKind) -> Self {
        match kind {
            bitcoin::NetworkKind::Main => Self::Main,
            bitcoin::NetworkKind::Test => Self::Test,
        }
    }
}

#[doc = r" Failure to validate or derive a wallet definition."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DefinitionError {
    #[doc = r" A resource limit was configured as zero."]
    #[error("definition limits must all be non-zero")]
    ZeroLimit,
    #[doc = r" No wallet members were supplied."]
    #[error("wallet definition must contain at least one member")]
    EmptyDefinition,
    #[doc = r" An encoded descriptor or address exceeded the per-input byte limit."]
    #[error("encoded wallet member is {bytes} bytes; maximum is {max}")]
    EncodedMemberTooLong {
        #[doc = r" Actual encoded size."]
        bytes: usize,
        #[doc = r" Configured maximum size."]
        max: usize,
    },
    #[doc = r" Parsing or multipath expansion would exceed the member limit."]
    #[error("wallet definition has {requested} members; maximum is {max}")]
    TooManyMembers {
        #[doc = r" Supplied or expanded member count."]
        requested: usize,
        #[doc = r" Configured maximum count."]
        max: usize,
    },
    #[doc = r" A descriptor could not be parsed or validated by Miniscript."]
    #[error("descriptor at position {position} is invalid: {detail}")]
    InvalidDescriptor {
        #[doc = r" Zero-based input position."]
        position: usize,
        #[doc = r" Sanitized parse failure detail."]
        detail: String,
    },
    #[doc = r" An extended public key was malformed or used an unsupported version prefix."]
    #[error("extended public key is invalid: {detail}")]
    InvalidXpub {
        #[doc = r" Sanitized parse failure detail."]
        detail: String,
    },
    #[doc = r" A descriptor included private key material."]
    #[error("descriptor at position {position} contains secret key material")]
    SecretKey {
        #[doc = r" Zero-based input position."]
        position: usize,
    },
    #[doc = r" A descriptor's BIP389 paths could not be expanded."]
    #[error("descriptor at position {position} has invalid multipath structure: {detail}")]
    DescriptorExpansion {
        #[doc = r" Zero-based input position."]
        position: usize,
        #[doc = r" Structural expansion failure detail."]
        detail: String,
    },
    #[doc = r" A descriptor contains an xpub for a different network kind."]
    #[error(
        "descriptor at position {position} contains an xpub for {}, expected {}",
        network_kind_label(*.actual),
        network_kind_label(*.expected)
    )]
    XpubNetworkMismatch {
        #[doc = r" Zero-based input position."]
        position: usize,
        #[doc = r" Expected main or test network kind."]
        expected: NetworkKind,
        #[doc = r" Encoded xpub network kind."]
        actual: NetworkKind,
    },
    #[doc = r" A public descriptor tries to derive through a hardened child."]
    #[error("public descriptor at position {position} contains hardened derivation")]
    DescriptorHardenedDerivation {
        #[doc = r" Zero-based input position."]
        position: usize,
    },
    #[doc = r" A public descriptor's suffix and wildcard exceed the BIP32 depth field."]
    #[error("public descriptor at position {position} exceeds the maximum BIP32 depth")]
    DescriptorPublicDerivationTooDeep {
        #[doc = r" Zero-based input position."]
        position: usize,
    },
    #[doc = r" An xpub suffix contains a hardened child that cannot be reached from a public key."]
    #[error("xpub suffix contains publicly unreachable hardened step {step}")]
    PublicHardenedDerivation {
        #[doc = r" Hardened child rendered in BIP32 path notation."]
        step: String,
    },
    #[doc = r" The xpub depth plus suffix and wildcard exceeds the BIP32 depth field."]
    #[error("xpub suffix and wildcard exceed the maximum BIP32 depth")]
    PublicDerivationTooDeep,
    #[doc = r" Supplied origin metadata exceeds the maximum representable BIP32 depth."]
    #[error("xpub origin path exceeds the maximum BIP32 depth")]
    OriginTooDeep,
    #[doc = r" A canonical identity field could not be framed with a 64-bit byte length."]
    #[error("wallet identity field length exceeds its 64-bit framing")]
    IdentityFieldTooLong,
    #[doc = r" A descriptor generated from an xpub specification was invalid."]
    #[error("could not construct descriptor from xpub specification: {detail}")]
    DescriptorConstruction {
        #[doc = r" Descriptor construction failure detail."]
        detail: String,
    },
    #[doc = r" A fixed address was malformed or invalid for the explicit network."]
    #[error("address at position {position} is invalid: {detail}")]
    InvalidAddress {
        #[doc = r" Zero-based input position."]
        position: usize,
        #[doc = r" Address parse or network validation detail."]
        detail: String,
    },
    #[doc = r" The requested half-open range was empty or reversed."]
    #[error("derivation range [{start}, {end}) must be non-empty")]
    EmptyDerivationRange {
        #[doc = r" Included start index."]
        start: u32,
        #[doc = r" Excluded end index."]
        end: u32,
    },
    #[doc = r" A derivation index falls in the hardened half of the BIP32 child space."]
    #[error("derivation index {index} is hardened")]
    HardenedDerivationIndex {
        #[doc = r" Rejected index."]
        index: u32,
    },
    #[doc = r" One derivation call exceeded the configured batch limit."]
    #[error("derivation batch contains {requested} scripts; maximum is {max}")]
    DerivationBatchTooLarge {
        #[doc = r" Requested number of scripts."]
        requested: u32,
        #[doc = r" Configured maximum batch size."]
        max: u32,
    },
    #[doc = r" A fixed member was requested with a range other than `[0, 1)`."]
    #[error("fixed wallet member requires range [0, 1), received [{start}, {end})")]
    FixedMemberRange {
        #[doc = r" Received included start index."]
        start: u32,
        #[doc = r" Received excluded end index."]
        end: u32,
    },
    #[doc = r" Public key derivation failed for one descriptor index."]
    #[error("could not derive member {member_id} at index {index}: {detail}")]
    Derivation {
        #[doc = r" Stable member identity."]
        member_id: MemberId,
        #[doc = r" Failed derivation index."]
        index: u32,
        #[doc = r" Public derivation failure detail."]
        detail: String,
    },
    #[doc = r" Deriving a member's fixed extended-key prefix failed."]
    #[error("could not derive the key prefix of member {member_id} for index {index}: {detail}")]
    PrefixDerivation {
        #[doc = r" Stable member identity."]
        member_id: MemberId,
        #[doc = r" First index of the batch whose prefix failed."]
        index: u32,
        #[doc = r" BIP32 derivation failure detail."]
        detail: String,
    },
    #[doc = r" Two distinct canonical members produced the same SHA-256 identity."]
    #[error("distinct wallet members produced the same member identity")]
    MemberIdCollision,
}

const fn network_kind_label(kind: NetworkKind) -> &'static str {
    match kind {
        NetworkKind::Main => "main network",
        NetworkKind::Test => "test network",
    }
}
