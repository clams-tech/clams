#![doc = "Validated Lightning channel and node identity types."]
use super::{CorrelationGroupId, Error, PaymentHash, fmt};

pub(super) use clams_ledger::MSATS_PER_SAT as MILLISATS_PER_SAT;

#[doc = r" A source-stable channel identifier safe to retain in posting-line identity."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChannelId(String);
impl ChannelId {
    #[doc = r" Validates a nonempty printable, non-space ASCII channel identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error when the value is empty or not printable ASCII."]
    pub fn new(value: &str) -> Result<Self, ChannelIdError> {
        if value.is_empty() {
            return Err(ChannelIdError::Empty);
        }
        if !value.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(ChannelIdError::InvalidCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Returns the source-native identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl serde::Serialize for ChannelId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}
impl<'de> serde::Deserialize<'de> for ChannelId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        Self::new(&String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}
impl fmt::Display for ChannelId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}
#[doc = r" A validation failure for a channel identifier."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ChannelIdError {
    #[doc = r" The identifier is empty."]
    #[error("channel id must not be empty")]
    Empty,
    #[doc = r" The identifier contains a space, control character, or non-ASCII byte."]
    #[error("channel id must contain only printable, non-space ASCII")]
    InvalidCharacter,
}
#[doc = r" A 32-byte AMP set identifier, distinct from every AMP child payment hash."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AmpSetId([u8; 32]);
impl AmpSetId {
    #[doc = r" Constructs an AMP set identifier from its protocol bytes."]
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    #[doc = r" Returns the protocol bytes."]
    #[must_use]
    pub const fn to_bytes(self) -> [u8; 32] {
        self.0
    }
}
impl fmt::Display for AmpSetId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(formatter, &self.0)
    }
}
#[doc = r" A 32-byte invoice payment address, called `payment_secret` in BOLT 11."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaymentAddress([u8; 32]);
impl PaymentAddress {
    #[doc = r" Constructs a payment address from its protocol bytes."]
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    #[doc = r" Returns the protocol bytes."]
    #[must_use]
    pub const fn to_bytes(self) -> [u8; 32] {
        self.0
    }
}
impl fmt::Display for PaymentAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(formatter, &self.0)
    }
}
pub(super) fn write_hex(formatter: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    for byte in bytes {
        write!(formatter, "{byte:02x}")?;
    }
    Ok(())
}
#[doc = r" Protocol evidence used to correlate source perspectives of a settlement."]
#[doc = r""]
#[doc = r" This is deliberately separate from source event identity. A payment hash may"]
#[doc = r" occur in multiple HTLCs or settlements. AMP is identified by its set ID and"]
#[doc = r" retains the reusable invoice payment address only as checked provenance."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettlementCorrelation {
    #[doc = r" A conventional hash-locked settlement."]
    PaymentHash {
        #[doc = r" The shared hash."]
        payment_hash: PaymentHash,
        #[doc = r" Explicit accounting correspondence between source perspectives."]
        group_id: Option<CorrelationGroupId>,
    },
    #[doc = r" An AMP settlement."]
    Amp {
        #[doc = r" The AMP HTLC-set identifier."]
        set_id: AmpSetId,
        #[doc = r" The reusable invoice payment address, when known."]
        payment_address: Option<PaymentAddress>,
        #[doc = r" Explicit accounting correspondence between source perspectives."]
        group_id: Option<CorrelationGroupId>,
    },
}
impl SettlementCorrelation {
    #[doc = r" Constructs conventional payment-hash correlation."]
    #[must_use]
    pub const fn payment_hash(payment_hash: PaymentHash) -> Self {
        Self::PaymentHash {
            payment_hash,
            group_id: None,
        }
    }

    #[doc = r" Constructs AMP-set correlation without a known payment address."]
    #[must_use]
    pub const fn amp(set_id: AmpSetId) -> Self {
        Self::Amp {
            set_id,
            payment_address: None,
            group_id: None,
        }
    }

    #[doc = r" Constructs AMP-set correlation with its reusable invoice payment address."]
    #[must_use]
    pub const fn amp_with_payment_address(
        set_id: AmpSetId,
        payment_address: PaymentAddress,
    ) -> Self {
        Self::Amp {
            set_id,
            payment_address: Some(payment_address),
            group_id: None,
        }
    }

    #[doc = r" Adds caller-established evidence that source events form one settlement."]
    #[doc = r""]
    #[doc = r" Required for mixed payment/invoice reconciliation, including a lone pair."]
    #[doc = r" This accounting evidence is not a BOLT wire field or a source-local group ID."]
    #[must_use]
    pub fn with_group_id(self, group_id: CorrelationGroupId) -> Self {
        match self {
            Self::PaymentHash { payment_hash, .. } => Self::PaymentHash {
                payment_hash,
                group_id: Some(group_id),
            },
            Self::Amp {
                set_id,
                payment_address,
                ..
            } => Self::Amp {
                set_id,
                payment_address,
                group_id: Some(group_id),
            },
        }
    }

    #[doc = r" Returns explicit grouping evidence, if supplied."]
    #[must_use]
    pub const fn group_id(&self) -> Option<&CorrelationGroupId> {
        match self {
            Self::PaymentHash { group_id, .. } | Self::Amp { group_id, .. } => group_id.as_ref(),
        }
    }

    #[doc = r" Returns the conventional payment hash, excluding AMP child hashes."]
    #[must_use]
    pub const fn payment_hash_value(&self) -> Option<PaymentHash> {
        match self {
            Self::PaymentHash { payment_hash, .. } => Some(*payment_hash),
            Self::Amp { .. } => None,
        }
    }
}
