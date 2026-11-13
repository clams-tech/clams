#![doc = "Bitcoin processing limits."]
use super::BitcoinGroupError;
use super::BitcoinNormalizationLimits;
use super::BitcoinSpendLimits;

#[doc = r" Aggregate bounds on one transaction group, independent of history length."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitcoinProcessingLimits {
    pub(super) max_observations: usize,
    pub(super) max_transaction_bytes: usize,
    pub(super) max_purpose_claims: usize,
    pub(super) max_evidence_refs: usize,
    pub(super) normalization: BitcoinNormalizationLimits,
    pub(super) spends: BitcoinSpendLimits,
}

impl BitcoinProcessingLimits {
    #[doc = r" Creates aggregate limits; the normalizer and spend checker add their own bounds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`BitcoinGroupError::ZeroLimit`] if an aggregate bound is zero."]
    pub fn try_new(
        max_observations: usize,
        max_transaction_bytes: usize,
        max_purpose_claims: usize,
        max_evidence_refs: usize,
        normalization: BitcoinNormalizationLimits,
        spends: BitcoinSpendLimits,
    ) -> Result<Self, BitcoinGroupError> {
        for (limit, value) in [
            ("observations", max_observations),
            ("transaction_bytes", max_transaction_bytes),
            ("purpose_claims", max_purpose_claims),
            ("evidence_refs", max_evidence_refs),
        ] {
            if value == 0 {
                return Err(BitcoinGroupError::ZeroLimit { limit });
            }
        }
        Ok(Self {
            max_observations,
            max_transaction_bytes,
            max_purpose_claims,
            max_evidence_refs,
            normalization,
            spends,
        })
    }

    #[doc = r" Returns the maximum submitted observations, including exact repeats."]
    #[must_use]
    pub const fn max_observations(self) -> usize {
        self.max_observations
    }

    #[doc = r" Returns the maximum sum of submitted transaction consensus byte sizes."]
    #[must_use]
    pub const fn max_transaction_bytes(self) -> usize {
        self.max_transaction_bytes
    }

    #[doc = r" Returns the maximum total submitted purpose claims."]
    #[must_use]
    pub const fn max_purpose_claims(self) -> usize {
        self.max_purpose_claims
    }

    #[doc = r" Returns the maximum retained normalization evidence references across the group."]
    #[must_use]
    pub const fn max_evidence_refs(self) -> usize {
        self.max_evidence_refs
    }

    #[doc = r" Returns the per-observation normalization limits."]
    #[must_use]
    pub const fn normalization(self) -> BitcoinNormalizationLimits {
        self.normalization
    }

    #[doc = r" Returns the aggregate input spend evidence limits."]
    #[must_use]
    pub const fn spends(self) -> BitcoinSpendLimits {
        self.spends
    }
}

impl Default for BitcoinProcessingLimits {
    fn default() -> Self {
        Self {
            max_observations: 128,
            max_transaction_bytes: 16_000_000,
            max_purpose_claims: 100_000,
            max_evidence_refs: 200_000,
            normalization: BitcoinNormalizationLimits::default(),
            spends: BitcoinSpendLimits::default(),
        }
    }
}
