#![doc = r" Sanitized Liquid descriptor and derivation error types."]

use thiserror::Error;

use super::DescriptorRejection;

#[doc = r" Sanitized descriptor and derivation failures."]
#[non_exhaustive]
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DescriptorError {
    #[doc = r" Input exceeded the pre-parse byte bound."]
    #[error("Liquid descriptor exceeds the byte limit")]
    DescriptorTooLong,
    #[doc = r" Native parsing, checksum validation, or safety validation failed."]
    #[error("invalid Liquid descriptor ({})", .0.label())]
    InvalidDescriptor(DescriptorRejection),
    #[doc = r" The descriptor did not contain a private SLIP-77 viewing capability."]
    #[error("unsupported confidential descriptor blinding key")]
    UnsupportedBlindingKey,
    #[doc = r" Only supported Elements public-key-hash and Taproot scripts are accepted."]
    #[error("unsupported Liquid descriptor script family")]
    UnsupportedScript,
    #[doc = r" The script key was not a compressed public key or public xpub."]
    #[error("unsupported public script key")]
    UnsupportedScriptKey,
    #[doc = r" Multipath descriptors require explicit multi-branch parsing."]
    #[error("multipath descriptors are unsupported")]
    MultipathDescriptor,
    #[doc = r" Actual public-key derivation included a hardened step."]
    #[error("hardened public derivation is unsupported")]
    HardenedDerivation,
    #[doc = r" Range bounds were reversed or empty."]
    #[error("derivation range must be nonempty and ordered")]
    InvalidRange,
    #[doc = r" Range crossed the hardened BIP32 index boundary."]
    #[error("derivation index must be below 2^31")]
    HardenedIndex,
    #[doc = r" One call requested more than [`super::MAX_DERIVATIONS`]."]
    #[error("derivation range exceeds the count limit")]
    TooManyDerivations,
    #[doc = r" A fixed descriptor was requested outside its sole `0..1` scope."]
    #[error("fixed descriptor accepts only derivation range 0..1")]
    FixedDescriptorRange,
    #[doc = r" A single index was outside the validated descriptor scope."]
    #[error("derivation index is outside descriptor scope")]
    IndexOutsideScope,
    #[doc = r" No key was available to derive for the validated request."]
    #[error("public descriptor derivation failed")]
    DerivationFailed,
    #[doc = r" Native public derivation rejected the validated request."]
    #[error("public key derivation failed")]
    PublicDerivation,
    #[doc = r" The derivation index is not a valid unhardened child number."]
    #[error("derivation index is not an unhardened child number")]
    ChildIndex,
    #[doc = r" SLIP-77 HMAC output was zero or outside the secp256k1 scalar field."]
    #[error("SLIP-77 derivation produced an invalid scalar")]
    InvalidSlip77Derivation,
    #[doc = r" Compressed 33-byte blinding public key encoding was invalid."]
    #[error("invalid compressed blinding public key: {0}")]
    InvalidBlindingPublicKey(String),
}

impl DescriptorError {
    pub(crate) fn rejected(error: &elements_miniscript::Error) -> Self {
        Self::InvalidDescriptor(DescriptorRejection::from(error))
    }
}
