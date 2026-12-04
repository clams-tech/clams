#![doc = "Public descriptor metadata for choosing discovery defaults before the wallet network is known."]

use super::{
    DefinitionError, DefinitionLimits, descriptor_expansion_count, wallet::parse_public_descriptor,
};
use bitcoin::{NetworkKind, bip32::ChildNumber, secp256k1::Secp256k1};
use miniscript::{
    ForEachKey,
    descriptor::{DescriptorPublicKey, Wildcard},
};

#[doc = "Standard receive and change suffixes, or the number of paths explicitly encoded by the exporter."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DescriptorPaths {
    #[doc = "Every extended key has the relative path `/0/*`."]
    Receive,
    #[doc = "Every extended key has the relative path `/1/*`."]
    Change,
    #[doc = "Every extended key has the relative paths `/<0;1>/*`."]
    ReceiveChange,
    #[doc = "No standard role can be inferred for these paths."]
    Other(usize),
}

#[doc = "Scan properties read from the public keys and derivations in a descriptor."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DescriptorShape {
    #[doc = "At least one key has a child-index wildcard."]
    pub ranged: bool,
    #[doc = "At least one extended public key explicitly encodes the main network."]
    pub mainnet_key: bool,
    #[doc = "The branch scope encoded by the supplied keys."]
    pub paths: DescriptorPaths,
}

static ALL_SECP: std::sync::LazyLock<Secp256k1<bitcoin::secp256k1::All>> =
    std::sync::LazyLock::new(Secp256k1::new);

impl DescriptorShape {
    #[doc = "Reads public keys, checksum and path scope without deriving scripts or assuming a network."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid descriptors, embedded secrets and inconsistent multipath lengths."]
    pub fn parse(encoded: &str, limits: DefinitionLimits) -> Result<Self, DefinitionError> {
        let descriptor = parse_public_descriptor(&ALL_SECP, 0, encoded, limits)?;
        let count = descriptor_expansion_count(&descriptor, 0)?;
        let mainnet_key = descriptor.for_any_key(|key| match key {
            DescriptorPublicKey::XPub(key) => key.xkey.network == NetworkKind::Main,
            DescriptorPublicKey::MultiXPub(key) => key.xkey.network == NetworkKind::Main,
            DescriptorPublicKey::Single(_) => false,
        });
        let mut common = None;
        let agrees = descriptor.for_each_key(|key| {
            let role = standard_paths(key);
            let first = *common.get_or_insert(role);
            first == role
        });
        Ok(Self {
            ranged: descriptor.has_wildcard(),
            mainnet_key,
            paths: common
                .flatten()
                .filter(|_| agrees)
                .unwrap_or(DescriptorPaths::Other(count)),
        })
    }
}

fn standard_paths(key: &DescriptorPublicKey) -> Option<DescriptorPaths> {
    match key {
        DescriptorPublicKey::XPub(key) if key.wildcard == Wildcard::Unhardened => {
            match key.derivation_path.as_ref() {
                [ChildNumber::Normal { index: 0 }] => Some(DescriptorPaths::Receive),
                [ChildNumber::Normal { index: 1 }] => Some(DescriptorPaths::Change),
                _ => None,
            }
        }
        DescriptorPublicKey::MultiXPub(key) if key.wildcard == Wildcard::Unhardened => {
            let [receive, change] = key.derivation_paths.paths().as_slice() else {
                return None;
            };
            match (receive.as_ref(), change.as_ref()) {
                ([ChildNumber::Normal { index: 0 }], [ChildNumber::Normal { index: 1 }]) => {
                    Some(DescriptorPaths::ReceiveChange)
                }
                _ => None,
            }
        }
        DescriptorPublicKey::Single(_)
        | DescriptorPublicKey::XPub(_)
        | DescriptorPublicKey::MultiXPub(_) => None,
    }
}
