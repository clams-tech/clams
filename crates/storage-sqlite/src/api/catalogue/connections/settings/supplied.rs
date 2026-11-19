#![doc = r" Supplied onchain-backed settings whose `source_id` configure may still choose."]

use super::{
    AddressConnectionConfiguration, BitcoinDescriptorConnectionConfiguration,
    BitcoinXpubConnectionConfiguration, DescriptorWalletDefinition,
    LiquidDescriptorConnectionConfiguration, LiquidDescriptorMember, XpubWalletDefinition,
};
use clams_ledger::OnchainSourceId;
use serde::Deserialize;
use std::fmt;

#[doc = r" Supplied address settings; `source_id` may be omitted."]
#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SuppliedAddressConfiguration {
    #[doc = r" Bitcoin network on which the supplied addresses are interpreted."]
    pub network: bitcoin::Network,
    #[doc = r" Bounded ordered raw address strings."]
    pub addresses: Vec<String>,
    #[doc = r" Bitcoin-chain onchain source, or `None` for configure to choose one; raw text so a malformed id is reported by field."]
    #[serde(default)]
    pub source_id: Option<String>,
}

impl SuppliedAddressConfiguration {
    #[doc = r" The stored settings with `source_id` resolved."]
    #[must_use]
    pub fn with_source(self, source_id: OnchainSourceId) -> AddressConnectionConfiguration {
        AddressConnectionConfiguration {
            network: self.network,
            addresses: self.addresses,
            source_id,
        }
    }
}

impl fmt::Debug for SuppliedAddressConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SuppliedAddressConfiguration(<redacted>)")
    }
}

#[doc = r" Supplied xpub settings; `source_id` may be omitted."]
#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SuppliedXpubConfiguration {
    #[doc = r" Bitcoin network on which the public extended keys are used."]
    pub network: bitcoin::Network,
    #[doc = r" Ordered public extended-key definitions."]
    pub definitions: Vec<XpubWalletDefinition>,
    #[doc = r" Bitcoin-chain onchain source, or `None` for configure to choose one; raw text so a malformed id is reported by field."]
    #[serde(default)]
    pub source_id: Option<String>,
}

impl SuppliedXpubConfiguration {
    #[doc = r" The stored settings with `source_id` resolved."]
    #[must_use]
    pub fn with_source(self, source_id: OnchainSourceId) -> BitcoinXpubConnectionConfiguration {
        BitcoinXpubConnectionConfiguration {
            network: self.network,
            definitions: self.definitions,
            source_id,
        }
    }
}

impl fmt::Debug for SuppliedXpubConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SuppliedXpubConfiguration(<redacted>)")
    }
}

#[doc = r" Supplied descriptor settings; `source_id` may be omitted."]
#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SuppliedDescriptorConfiguration {
    #[doc = r" Bitcoin network on which the public descriptors are used."]
    pub network: bitcoin::Network,
    #[doc = r" Ordered public descriptor definitions."]
    pub definitions: Vec<DescriptorWalletDefinition>,
    #[doc = r" Bitcoin-chain onchain source, or `None` for configure to choose one; raw text so a malformed id is reported by field."]
    #[serde(default)]
    pub source_id: Option<String>,
}

impl SuppliedDescriptorConfiguration {
    #[doc = r" The stored settings with `source_id` resolved."]
    #[must_use]
    pub fn with_source(
        self,
        source_id: OnchainSourceId,
    ) -> BitcoinDescriptorConnectionConfiguration {
        BitcoinDescriptorConnectionConfiguration {
            network: self.network,
            definitions: self.definitions,
            source_id,
        }
    }
}

impl fmt::Debug for SuppliedDescriptorConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SuppliedDescriptorConfiguration(<redacted>)")
    }
}

#[doc = r" Supplied Liquid descriptor settings; `source_id` may be omitted."]
#[derive(Clone, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SuppliedLiquidDescriptorConfiguration {
    #[doc = r" Native policy asset; when absent it is inferred at the first sync where known."]
    #[serde(default)]
    pub policy_asset: Option<elements::AssetId>,
    #[doc = r" Watch-only confidential descriptor members."]
    pub members: Vec<LiquidDescriptorMember>,
    #[doc = r" Liquid-chain onchain source, or `None` for configure to choose one; raw text so a malformed id is reported by field."]
    #[serde(default)]
    pub source_id: Option<String>,
}

impl SuppliedLiquidDescriptorConfiguration {
    #[doc = r" The stored settings with `source_id` resolved."]
    #[must_use]
    pub fn with_source(
        self,
        source_id: OnchainSourceId,
    ) -> LiquidDescriptorConnectionConfiguration {
        LiquidDescriptorConnectionConfiguration {
            policy_asset: self.policy_asset,
            members: self.members,
            source_id,
        }
    }
}

impl fmt::Debug for SuppliedLiquidDescriptorConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SuppliedLiquidDescriptorConfiguration(<redacted>)")
    }
}
