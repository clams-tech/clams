#![doc = r" Ranged Bitcoin wallet settings: provider source, definitions and discovery targets."]

use super::{
    ConfigurationReason, ConfigurationRule, Deserialize, FieldProblem, MAX_WALLET_DEFINITION_BYTES,
    MAX_WALLET_DEFINITIONS, Serialize, StorageError, bounded_text, entries, within,
};
use std::fmt;

#[doc = r" Credential-free provider settings shared by ranged Bitcoin wallets."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WalletProviderConfiguration {
    #[doc = r" Resolved provider endpoint. Always empty in a supplied configuration; the"]
    #[doc = r" engine fills it from the referenced onchain source."]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub endpoint: String,
    #[doc = r" Catalogue onchain source UUID (Electrum, Bitcoin RPC, or Esplora); required."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
}

impl WalletProviderConfiguration {
    #[doc = r" Checks the source-only provider contract."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken field or rule."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        if !self.endpoint.is_empty() {
            return Err(ConfigurationRule::WalletProviderSourceOnly.into());
        }
        let source = self
            .source_id
            .as_deref()
            .filter(|value| !value.is_empty())
            .ok_or(ConfigurationReason::field(
                "provider.source_id",
                FieldProblem::Required,
            ))?;
        if source.len() > 36 || source.parse::<clams_ledger::OnchainSourceId>().is_err() {
            return Err(ConfigurationReason::field(
                "provider.source_id",
                FieldProblem::Format {
                    expected: "an onchain source UUID",
                },
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for WalletProviderConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WalletProviderConfiguration(<redacted>)")
    }
}

#[doc = r" Explicit finite or gap-limited policy over a half-open derivation range."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WalletDiscoveryTarget {
    #[doc = r" First non-hardened derivation index included in the target range."]
    pub start: u32,
    #[doc = r" Exclusive end index; it must exceed `start` and be at most the hardened boundary."]
    pub end: u32,
    #[doc = r" Finite-range or gap-limited stopping rule for this wallet member."]
    pub policy: WalletDiscoveryPolicy,
}

impl WalletDiscoveryTarget {
    #[doc = r" Checks the half-open range and any gap limit against the hardened boundary."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken target field."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        const HARDENED: u64 = 1 << 31;
        if self.end <= self.start {
            return Err(ConfigurationReason::field(
                "definitions.target.end",
                FieldProblem::Exceeds {
                    other: "definitions.target.start",
                },
            ));
        }
        within("definitions.target.end", u64::from(self.end), 1, HARDENED)?;
        if let WalletDiscoveryPolicy::GapLimited { gap_limit } = self.policy {
            within(
                "definitions.target.policy.gap_limited.gap_limit",
                u64::from(gap_limit),
                1,
                HARDENED,
            )?;
        }
        Ok(())
    }
}

#[doc = r" Termination policy for one normalized wallet member."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum WalletDiscoveryPolicy {
    #[doc = r" Traverse the complete declared half-open range."]
    Finite,
    #[doc = r" Stop a member's traversal after its configured gap of unused indexes."]
    GapLimited {
        #[doc = r" Positive consecutive unused indexes that stop traversal, bounded by the hardened boundary."]
        gap_limit: u32,
    },
}

#[doc = r" Public extended-key origin metadata; applications parse it semantically."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct XpubOrigin {
    #[doc = r" Raw key-origin fingerprint associated with the public extended key."]
    pub fingerprint: String,
    #[doc = r" Raw derivation path from the master key to the extended key."]
    pub path: String,
}

#[doc = r" Explicit script form for a public extended-key definition."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum WalletScriptType {
    #[doc = r" Pay-to-public-key-hash output script form."]
    Pkh,
    #[doc = r" Pay-to-witness-public-key-hash wrapped in pay-to-script-hash."]
    ShWpkh,
    #[doc = r" Native pay-to-witness-public-key-hash output script form."]
    Wpkh,
    #[doc = r" Pay-to-taproot output script form."]
    Tr,
}

impl WalletScriptType {
    #[doc = r" Stable lowercase name matching the serialized form."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pkh => "pkh",
            Self::ShWpkh => "sh_wpkh",
            Self::Wpkh => "wpkh",
            Self::Tr => "tr",
        }
    }
}

#[doc = r" Wildcard policy for a public extended-key definition."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum XpubWildcard {
    #[doc = r" Do not derive a wildcard child from this extended key definition."]
    None,
    #[doc = r" Derive only non-hardened wildcard child indexes."]
    Unhardened,
}

impl XpubWildcard {
    #[doc = r" Stable lowercase name matching the serialized form."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Unhardened => "unhardened",
        }
    }
}

#[doc = r" One raw public extended-key definition and its explicit discovery target."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct XpubWalletDefinition {
    #[doc = r" Raw public extended-key text; application code parses it on every use."]
    pub xpub: String,
    #[doc = r" Optional raw origin metadata accompanying the extended key."]
    pub origin: Option<XpubOrigin>,
    #[doc = r" Raw derivation suffix applied after the extended-key origin."]
    pub suffix: String,
    #[doc = r" Script construction form selected for derived public keys."]
    pub script_type: WalletScriptType,
    #[doc = r" Whether and how the definition derives wildcard child indexes."]
    pub wildcard: XpubWildcard,
    #[doc = r" Explicit half-open or gap-limited discovery target for this definition."]
    pub target: WalletDiscoveryTarget,
}

#[doc = r" Typed xpub connection settings retained exactly as supplied."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BitcoinXpubConnectionConfiguration {
    #[doc = r" Bitcoin network on which this public extended-key definition is used."]
    pub network: bitcoin::Network,
    #[doc = r" Ordered public extended-key definitions included in the connection."]
    pub definitions: Vec<XpubWalletDefinition>,
    #[doc = r" The onchain source the wallet syncs through."]
    pub provider: WalletProviderConfiguration,
}

impl BitcoinXpubConnectionConfiguration {
    #[doc = r" Checks definition count, text bounds, targets and provider."]
    #[doc = r""]
    #[doc = r" Key and path semantics remain the application's to parse."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken field or rule."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        check_definition_count(self.definitions.len())?;
        self.provider.check()?;
        for definition in &self.definitions {
            bounded_text(
                "definitions.xpub",
                &definition.xpub,
                MAX_WALLET_DEFINITION_BYTES,
            )?;
            bounded_text(
                "definitions.suffix",
                &definition.suffix,
                MAX_WALLET_DEFINITION_BYTES,
            )?;
            if let Some(origin) = &definition.origin {
                bounded_text("definitions.origin.fingerprint", &origin.fingerprint, 64)?;
                bounded_text(
                    "definitions.origin.path",
                    &origin.path,
                    MAX_WALLET_DEFINITION_BYTES,
                )?;
            }
            definition.target.check()?;
        }
        Ok(())
    }

    pub(super) fn validate(&self) -> Result<(), StorageError> {
        Ok(self.check()?)
    }
}

impl fmt::Debug for BitcoinXpubConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BitcoinXpubConnectionConfiguration(<redacted>)")
    }
}

#[doc = r" One raw public descriptor and its explicit discovery target."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DescriptorWalletDefinition {
    #[doc = r" Raw public descriptor text; application code parses it on every use."]
    pub descriptor: String,
    #[doc = r" Explicit half-open or gap-limited discovery target for this descriptor."]
    pub target: WalletDiscoveryTarget,
}

#[doc = r" Typed descriptor connection settings retained exactly as supplied."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BitcoinDescriptorConnectionConfiguration {
    #[doc = r" Bitcoin network on which these public descriptors are used."]
    pub network: bitcoin::Network,
    #[doc = r" Ordered public descriptor definitions included in the connection."]
    pub definitions: Vec<DescriptorWalletDefinition>,
    #[doc = r" The onchain source the wallet syncs through."]
    pub provider: WalletProviderConfiguration,
}

impl BitcoinDescriptorConnectionConfiguration {
    #[doc = r" Checks definition count, text bounds, targets and provider."]
    #[doc = r""]
    #[doc = r" Descriptor semantics remain the application's to parse."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first broken field or rule."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        check_definition_count(self.definitions.len())?;
        self.provider.check()?;
        for definition in &self.definitions {
            bounded_text(
                "definitions.descriptor",
                &definition.descriptor,
                MAX_WALLET_DEFINITION_BYTES,
            )?;
            definition.target.check()?;
        }
        Ok(())
    }

    pub(super) fn validate(&self) -> Result<(), StorageError> {
        Ok(self.check()?)
    }
}

impl fmt::Debug for BitcoinDescriptorConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BitcoinDescriptorConnectionConfiguration(<redacted>)")
    }
}

fn check_definition_count(count: usize) -> Result<(), ConfigurationReason> {
    entries("definitions", count, 1, MAX_WALLET_DEFINITIONS)
}
