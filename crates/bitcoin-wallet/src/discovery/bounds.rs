#![doc = r" Validated gap limits and discovery targets."]

use thiserror::Error;

use crate::definition::DerivationRange;
#[doc = r" The largest supported consecutive-unused gap."]
pub const MAX_GAP_LIMIT: u32 = 1 << 31;

#[doc = r" A validated consecutive-unused-script limit."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GapLimit(u32);

impl GapLimit {
    #[doc = r" Validates a gap limit."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`GapLimitError`] for zero or values outside the derivation"]
    #[doc = r" index domain."]
    pub const fn try_new(value: u32) -> Result<Self, GapLimitError> {
        if value == 0 {
            Err(GapLimitError::Zero)
        } else if value > MAX_GAP_LIMIT {
            Err(GapLimitError::TooLarge {
                maximum: MAX_GAP_LIMIT,
                actual: value,
            })
        } else {
            Ok(Self(value))
        }
    }

    #[doc = r" Returns the validated limit."]
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

#[doc = r" Why a gap-limit value is invalid."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum GapLimitError {
    #[doc = r" A gap assumption cannot use a zero-length gap."]
    #[error("discovery gap limit must be greater than zero")]
    Zero,
    #[doc = r" The gap limit exceeds the derivation index domain."]
    #[error("discovery gap limit {actual} exceeds maximum {maximum}")]
    TooLarge {
        #[doc = r" The library limit."]
        maximum: u32,
        #[doc = r" The rejected value."]
        actual: u32,
    },
}

#[doc = r" The bounded policy for one discovery run."]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DiscoveryTarget {
    range: DerivationRange,
    policy: DiscoveryPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum DiscoveryPolicy {
    Finite,
    GapLimited(GapLimit),
}

impl DiscoveryTarget {
    #[doc = r" Scans every index in a finite range."]
    #[must_use]
    pub const fn finite(range: DerivationRange) -> Self {
        Self {
            range,
            policy: DiscoveryPolicy::Finite,
        }
    }

    #[doc = r" Scans until the gap is satisfied or the mandatory range cap is reached."]
    #[must_use]
    pub const fn gap_limited(range_cap: DerivationRange, gap_limit: GapLimit) -> Self {
        Self {
            range: range_cap,
            policy: DiscoveryPolicy::GapLimited(gap_limit),
        }
    }

    #[doc = r" Returns the complete hard-bounded derivation range."]
    #[must_use]
    pub const fn range(&self) -> &DerivationRange {
        &self.range
    }

    #[doc = r" Returns the gap limit, or `None` for a finite-range scan."]
    #[must_use]
    pub const fn gap_limit(&self) -> Option<GapLimit> {
        match self.policy {
            DiscoveryPolicy::Finite => None,
            DiscoveryPolicy::GapLimited(limit) => Some(limit),
        }
    }
}
