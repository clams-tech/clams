#![doc = r" Configuration rules reported by configuration validation."]

use crate::api::catalogue::OnchainChain;
use std::fmt;

#[doc = r" A broken settings rule that spans fields or definitions."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigurationRule {
    #[doc = r" A ranged-wallet provider names an endpoint instead of only a catalogue source."]
    WalletProviderSourceOnly,
    #[doc = r" Two definitions describe the same wallet member and target range."]
    DuplicateWalletMember,
    #[doc = r" Two definitions give one wallet member overlapping target ranges."]
    OverlappingTargetRanges,
    #[doc = r" Two definitions repeat the same canonical descriptor."]
    DuplicateDescriptor,
    #[doc = r" Members derive more scripts than one connection accepts."]
    TooManyDerivedScripts {
        #[doc = r" Most derived scripts accepted."]
        max: usize,
    },
    #[doc = r" A definition without a wildcard uses a target other than the single index 0."]
    FixedMemberTarget,
    #[doc = r" An xpub suffix or origin cannot be derived publicly within BIP32 depth."]
    UnsupportedXpubDerivation,
    #[doc = r" Definitions expand to more wallet members than one connection accepts."]
    TooManyWalletMembers {
        #[doc = r" Most expanded members accepted."]
        max: usize,
    },
    #[doc = r" The encoded settings exceed the settings byte bound."]
    SettingsTooLarge {
        #[doc = r" Most encoded bytes accepted."]
        max_bytes: usize,
    },
    #[doc = r" A Commando endpoint names a node other than `node_id`."]
    CommandoNodeIdMismatch,
    #[doc = r" `source_id` does not name a registered onchain source."]
    UnregisteredOnchainSource,
    #[doc = r" The named onchain source serves a chain other than the connection's."]
    WrongChainOnchainSource {
        #[doc = r" Chain the connection reads."]
        expected: OnchainChain,
    },
}

impl ConfigurationRule {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::WalletProviderSourceOnly => "wallet_provider_endpoint_not_accepted",
            Self::DuplicateWalletMember => "duplicate_wallet_member",
            Self::OverlappingTargetRanges => "overlapping_target_ranges",
            Self::DuplicateDescriptor => "duplicate_descriptor",
            Self::TooManyDerivedScripts { .. } => "too_many_derived_scripts",
            Self::FixedMemberTarget => "fixed_member_target",
            Self::UnsupportedXpubDerivation => "unsupported_xpub_derivation",
            Self::TooManyWalletMembers { .. } => "too_many_wallet_members",
            Self::SettingsTooLarge { .. } => "settings_too_large",
            Self::CommandoNodeIdMismatch => "commando_node_id_mismatch",
            Self::UnregisteredOnchainSource => "unregistered_onchain_source",
            Self::WrongChainOnchainSource { .. } => "wrong_chain_onchain_source",
        }
    }

    pub(super) fn describe(self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WalletProviderSourceOnly => {
                formatter.write_str("wallet provider requires source_id; endpoint is not accepted")
            }
            Self::DuplicateWalletMember => {
                formatter.write_str("definitions repeat a wallet member with the same target range")
            }
            Self::OverlappingTargetRanges => {
                formatter.write_str("definitions give one wallet member overlapping target ranges")
            }
            Self::DuplicateDescriptor => {
                formatter.write_str("definitions repeat the same canonical descriptor")
            }
            Self::TooManyDerivedScripts { max } => {
                write!(formatter, "members derive more than {max} scripts")
            }
            Self::FixedMemberTarget => formatter.write_str(
                "a definition without a wildcard requires target start 0, end 1 and policy finite",
            ),
            Self::UnsupportedXpubDerivation => formatter
                .write_str("xpub derivation must use unhardened suffix steps within BIP32 depth"),
            Self::TooManyWalletMembers { max } => {
                write!(
                    formatter,
                    "definitions expand to more than {max} wallet members"
                )
            }
            Self::SettingsTooLarge { max_bytes } => {
                write!(formatter, "connection settings exceed {max_bytes} bytes")
            }
            Self::CommandoNodeIdMismatch => {
                formatter.write_str("Commando endpoint node id must equal node_id")
            }
            Self::UnregisteredOnchainSource => {
                formatter.write_str("source_id does not name a registered onchain source")
            }
            Self::WrongChainOnchainSource { expected } => write!(
                formatter,
                "source_id names an onchain source of another chain; choose a {expected} source (onchain add --chain {expected})"
            ),
        }
    }
}
