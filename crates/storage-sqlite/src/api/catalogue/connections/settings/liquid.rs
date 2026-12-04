#![doc = r" Public Liquid connection settings and finite script derivation."]

use super::super::{StorageError, invalid};
use super::{ConfigurationReason, ConfigurationRule, FieldProblem, entries};
use crate::api::bounded;
use clams_ledger::OnchainSourceId;
use clams_liquid_wallet::{DerivationRange, PublicDescriptor};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod known_networks;
use known_networks::known_policy_asset;
pub use known_networks::liquid_mainnet_genesis;

#[doc = r" Maximum separately ranged public definitions in one connection."]
pub const MAX_LIQUID_DESCRIPTOR_MEMBERS: usize = 4;
#[doc = r" Maximum exact scripts derived across every member range."]
pub const MAX_LIQUID_DERIVED_SCRIPTS: usize = 100;
#[doc = r" One exact script and stable provenance reference derived from public settings."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiquidDerivedScript {
    #[doc = r" Descriptor member ordinal."]
    pub member: u32,
    #[doc = r" Derivation index inside the member."]
    pub index: u32,
    #[doc = r" Exact native Elements locking script."]
    pub script: elements::Script,
}

#[doc = r" One canonical public Liquid descriptor and explicit half-open derivation range."]
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidDescriptorMember {
    #[doc = r" Exact canonical public descriptor, including checksum."]
    pub descriptor: String,
    #[doc = r" Inclusive unhardened derivation index."]
    pub start: u32,
    #[doc = r" Exclusive unhardened derivation index."]
    pub end_exclusive: u32,
}

const MEMBER_DESCRIPTOR: ConfigurationReason = ConfigurationReason::field(
    "members.descriptor",
    FieldProblem::Format {
        expected: "a canonical public Liquid descriptor with checksum",
    },
);

impl LiquidDescriptorMember {
    pub(crate) fn validated_descriptor(
        &self,
    ) -> Result<(PublicDescriptor, DerivationRange), ConfigurationReason> {
        let Ok(descriptor) = PublicDescriptor::parse(&self.descriptor) else {
            return Err(MEMBER_DESCRIPTOR);
        };
        if descriptor.canonical_descriptor() != self.descriptor {
            return Err(MEMBER_DESCRIPTOR);
        }
        let Ok(range) = DerivationRange::new(self.start, self.end_exclusive) else {
            return Err(ConfigurationReason::field(
                "members.end_exclusive",
                FieldProblem::Format {
                    expected: "greater than members.start within the unhardened index range",
                },
            ));
        };
        if descriptor.derive(range).is_err() {
            return Err(MEMBER_DESCRIPTOR);
        }
        Ok((descriptor, range))
    }
}

impl std::fmt::Debug for LiquidDescriptorMember {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("LiquidDescriptorMember(<redacted>)")
    }
}

#[doc = r" Credential-free public Liquid descriptor archive settings."]
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidDescriptorConnectionConfiguration {
    #[doc = r" Native policy asset; when absent it is inferred for Liquid mainnet and testnet from the"]
    #[doc = r" genesis hash the source reports at the first sync."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_asset: Option<elements::AssetId>,
    #[doc = r" Canonical finite public descriptor members."]
    pub members: Vec<LiquidDescriptorMember>,
    #[doc = r" Registered liquid-chain onchain source that serves script history."]
    #[serde(with = "crate::api::catalogue::serialization::onchain_source_id")]
    pub source_id: OnchainSourceId,
}

impl LiquidDescriptorConnectionConfiguration {
    #[doc = r" The policy asset on the network with `genesis`: the configured one, else the known one."]
    #[doc = r""]
    #[doc = r" `None` means the network is neither Liquid mainnet nor testnet and no `policy_asset` is set."]
    #[must_use]
    pub fn policy_asset_on(&self, genesis: &elements::BlockHash) -> Option<elements::AssetId> {
        self.policy_asset.or_else(|| known_policy_asset(genesis))
    }

    #[doc = r" The catalogue reference naming the policy asset on the network with `genesis`."]
    #[doc = r""]
    #[doc = r" `None` when [`Self::policy_asset_on`] knows no policy asset for that network."]
    #[must_use]
    pub fn policy_asset_reference(
        &self,
        genesis: &elements::BlockHash,
    ) -> Option<crate::api::catalogue::AssetReference> {
        self.policy_asset_on(genesis)
            .map(|asset| crate::api::catalogue::AssetReference::Token {
                network: genesis.to_string(),
                identity: asset.to_string(),
            })
    }

    pub(crate) fn validate(&self) -> Result<(), StorageError> {
        self.check()?;
        bounded(self, super::MAX_CONNECTION_SETTINGS_BYTES)
    }

    #[doc = r" Checks members and derived scripts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken field or rule."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        entries(
            "members",
            self.members.len(),
            1,
            MAX_LIQUID_DESCRIPTOR_MEMBERS,
        )?;
        self.check_member_scripts()
    }

    #[doc = r" Rejects duplicate descriptors, overlapping scripts, or too many derived scripts."]
    fn check_member_scripts(&self) -> Result<(), ConfigurationReason> {
        let mut definitions = BTreeSet::new();
        let mut scripts = BTreeSet::new();
        for member in &self.members {
            let (descriptor, range) = member.validated_descriptor()?;
            if !definitions.insert(member.descriptor.as_str()) {
                return Err(ConfigurationRule::DuplicateDescriptor.into());
            }
            let Ok(derived) = descriptor.derive(range) else {
                return Err(MEMBER_DESCRIPTOR);
            };
            for derived in derived {
                if !scripts.insert(derived.script_pubkey().as_bytes().to_vec()) {
                    return Err(ConfigurationRule::OverlappingTargetRanges.into());
                }
            }
        }
        if scripts.len() > MAX_LIQUID_DERIVED_SCRIPTS {
            return Err(ConfigurationRule::TooManyDerivedScripts {
                max: MAX_LIQUID_DERIVED_SCRIPTS,
            }
            .into());
        }
        Ok(())
    }

    #[doc = r" Rederives the complete finite script selection in member and index order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid canonical descriptors, ranges, overlaps or scope limits."]
    pub fn derived_scripts(&self) -> Result<Vec<LiquidDerivedScript>, StorageError> {
        self.validate()?;
        let mut values = Vec::new();
        for (member_ordinal, member) in self.members.iter().enumerate() {
            let (descriptor, range) = member.validated_descriptor()?;
            for (offset, derived) in descriptor
                .derive(range)
                .map_err(StorageError::invalid_because(
                    "invalid Liquid descriptor derivation",
                ))?
                .into_iter()
                .enumerate()
            {
                let offset = u32::try_from(offset)
                    .map_err(StorageError::invalid_because("invalid range"))?;
                let index = member
                    .start
                    .checked_add(offset)
                    .ok_or_else(|| invalid("invalid range"))?;
                values.push(LiquidDerivedScript {
                    member: u32::try_from(member_ordinal)
                        .map_err(StorageError::invalid_because("invalid range"))?,
                    index,
                    script: elements::Script::from(derived.script_pubkey().as_bytes().to_vec()),
                });
            }
        }
        Ok(values)
    }
}

impl std::fmt::Debug for LiquidDescriptorConnectionConfiguration {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("LiquidDescriptorConnectionConfiguration(<redacted>)")
    }
}
