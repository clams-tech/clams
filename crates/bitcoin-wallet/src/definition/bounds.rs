#![doc = r" Bounds."]

use super::DefinitionError;

pub(super) const HARDENED_INDEX: u32 = 1 << 31;

#[doc = r" Resource limits applied while accepting definitions and deriving scripts."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DefinitionLimits {
    pub(super) descriptor_bytes: usize,
    pub(super) members: usize,
    pub(super) derivation_batch: u32,
}

impl DefinitionLimits {
    #[doc = r" Builds non-zero limits."]
    #[doc = r""]
    #[doc = r" `max_descriptor_bytes` applies separately to each supplied or generated descriptor."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DefinitionError::ZeroLimit`] if any limit is zero."]
    pub const fn try_new(
        max_descriptor_bytes: usize,
        max_members: usize,
        max_derivation_batch: u32,
    ) -> Result<Self, DefinitionError> {
        if max_descriptor_bytes == 0 || max_members == 0 || max_derivation_batch == 0 {
            return Err(DefinitionError::ZeroLimit);
        }
        Ok(Self {
            descriptor_bytes: max_descriptor_bytes,
            members: max_members,
            derivation_batch: max_derivation_batch,
        })
    }

    #[doc = r" Returns the maximum encoded bytes accepted for one descriptor."]
    #[must_use]
    pub const fn max_descriptor_bytes(self) -> usize {
        self.descriptor_bytes
    }

    #[doc = r" Returns the maximum number of expanded wallet members."]
    #[must_use]
    pub const fn max_members(self) -> usize {
        self.members
    }

    #[doc = r" Returns the maximum scripts produced by one member derivation."]
    #[must_use]
    pub const fn max_derivation_batch(self) -> u32 {
        self.derivation_batch
    }
}

impl Default for DefinitionLimits {
    fn default() -> Self {
        Self {
            descriptor_bytes: 16 * 1024,
            members: 1_024,
            derivation_batch: 10_000,
        }
    }
}

#[doc = r" A validated, non-empty, half-open BIP32 derivation range."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DerivationRange {
    pub(super) start: u32,
    pub(super) end: u32,
}

impl DerivationRange {
    #[doc = r" Validates `[start, end)`, requiring at least one unhardened index."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error when the range is empty, reversed, or contains a hardened index."]
    pub const fn try_new(start: u32, end: u32) -> Result<Self, DefinitionError> {
        if start >= end {
            return Err(DefinitionError::EmptyDerivationRange { start, end });
        }
        if end > HARDENED_INDEX {
            return Err(DefinitionError::HardenedDerivationIndex {
                index: end.saturating_sub(1),
            });
        }
        Ok(Self { start, end })
    }

    #[doc = r" Returns the first included index."]
    #[must_use]
    pub const fn start(self) -> u32 {
        self.start
    }

    #[doc = r" Returns the excluded end index."]
    #[must_use]
    pub const fn end(self) -> u32 {
        self.end
    }

    #[doc = r" Returns the number of included indices."]
    #[must_use]
    pub const fn len(self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    #[doc = r" Always returns false because empty ranges cannot be constructed."]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        false
    }
}

pub(super) const fn check_encoded_len(
    encoded: &str,
    limits: DefinitionLimits,
) -> Result<(), DefinitionError> {
    if encoded.len() > limits.descriptor_bytes {
        return Err(DefinitionError::EncodedMemberTooLong {
            bytes: encoded.len(),
            max: limits.descriptor_bytes,
        });
    }
    Ok(())
}
