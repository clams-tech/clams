#![doc = "Bitcoin wallet ownership, purpose, funding and closing choices."]

use crate::archive::{
    ArchiveOutPoint, ArchiveOwnershipTarget, ArchivePurpose, ArchivePurposeTarget,
    ArchiveSpendCandidate, ClosingApplicationInput, FundingApplicationInput, SupportInput,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod resolution;
pub use resolution::PolicyResolution;

mod allocation;
pub use allocation::{Allocation, AllocationShare, AllocationTransfer};

mod persisted;

#[doc = "Choices the archive applies to one wallet connection's archived transactions."]
#[doc = ""]
#[doc = "Evidence references inside `closing` that name records the policy itself supplies use the"]
#[doc = "source `clams-policy:<connection-uuid>`, with support records named `closing-support:<name>`."]
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BitcoinWalletPolicy {
    #[doc = "Ownership of exact outputs or scripts, overriding what the archive implies."]
    #[serde(default)]
    pub ownership: Vec<OwnershipAssertion>,
    #[doc = "Economic purpose of individual inputs and outputs."]
    #[serde(default)]
    pub purposes: Vec<PurposeAssertion>,
    #[doc = "Candidate spends of individual outputs."]
    #[serde(default)]
    pub spend_sets: Vec<SpendSetAssertion>,
    #[doc = "Whether every relevant historical channel is accounted for by this policy."]
    #[serde(default)]
    pub channel_coverage_complete: bool,
    #[doc = "Channel-funding facts for one funding transaction."]
    #[serde(default)]
    pub funding: Option<FundingApplicationInput>,
    #[doc = "Cooperative-close facts for one closing transaction."]
    #[serde(default)]
    pub closing: Option<ClosingPolicy>,
    #[doc = "Explicit collaborative value allocations, keyed by canonical transaction id."]
    #[serde(default)]
    pub allocations: BTreeMap<String, Allocation>,
}

#[doc = "Ownership of one exact output or script."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OwnershipAssertion {
    #[doc = "Exact output or script bytes (lowercase hex in JSON)."]
    pub target: ArchiveOwnershipTarget,
    #[doc = "True when the connection owns the target, false when it explicitly does not."]
    pub owned: bool,
}

#[doc = "Economic purpose of one input or output."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PurposeAssertion {
    #[doc = "Canonical transaction id."]
    pub txid: String,
    #[doc = "The input or output the purpose describes."]
    pub target: ArchivePurposeTarget,
    #[doc = "Asserted purpose."]
    pub purpose: ArchivePurpose,
}

#[doc = "All candidate spends of one output."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SpendSetAssertion {
    #[doc = "The spent output."]
    pub outpoint: ArchiveOutPoint,
    #[doc = "True asserts no other candidate exists."]
    pub complete: bool,
    #[doc = "Candidate spending transactions."]
    pub candidates: Vec<ArchiveSpendCandidate>,
}

#[doc = "A cooperative close with the supporting records its evidence references name."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClosingPolicy {
    #[doc = "The typed close."]
    pub application: ClosingApplicationInput,
    #[doc = "Non-transaction evidence the application references."]
    #[serde(default)]
    pub support: Vec<SupportInput>,
}

impl BitcoinWalletPolicy {
    #[doc = "Deserializes a persisted Bitcoin wallet policy, ignoring unknown fields for forward compatibility."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a serde deserialization error when known fields have invalid shapes or types."]
    pub fn deserialize_persisted<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        persisted::deserialize_persisted(deserializer)
    }

    #[doc = "Deserializes an optional persisted Bitcoin wallet policy, ignoring unknown fields for forward compatibility."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a serde deserialization error when known fields have invalid shapes or types."]
    pub fn deserialize_persisted_option<'de, D>(deserializer: D) -> Result<Option<Self>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        persisted::deserialize_persisted_option(deserializer)
    }

    #[doc = "Parses a persisted Bitcoin wallet policy from JSON bytes, ignoring unknown fields."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a JSON error when the bytes are malformed or known fields have invalid types."]
    pub fn from_persisted_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        persisted::from_persisted_json(bytes)
    }
}
