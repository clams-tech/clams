#![doc = r" Extended public key parsing (BIP-32 and SLIP-132) and descriptor specifications."]

use std::fmt;
use std::str::FromStr;

use super::{DefinitionError, NetworkKind};
use bitcoin::bip32::{DerivationPath, KeySource, Xpub};
use miniscript::Descriptor;
use miniscript::descriptor::{DescriptorPublicKey, DescriptorXKey, Wildcard};

#[doc = r" BIP-32 serialized extended key payload length before `Base58Check` encoding."]
const XPUB_PAYLOAD_LEN: usize = 78;

#[doc = r" Upper bound on `Base58Check` characters for a 78-byte extended public key payload."]
const MAX_ENCODED_XPUB_BYTES: usize = 128;

#[doc = r" BIP-32 mainnet extended public key prefix (`xpub`)."]
const XPUB_VERSION: [u8; 4] = [0x04, 0x88, 0xB2, 0x1E];

#[doc = r" SLIP-132 mainnet wrapped-SegWit single-signature prefix (`ypub`)."]
const YPUB_VERSION: [u8; 4] = [0x04, 0x9D, 0x7C, 0xB2];

#[doc = r" SLIP-132 mainnet native-SegWit single-signature prefix (`zpub`)."]
const ZPUB_VERSION: [u8; 4] = [0x04, 0xB2, 0x47, 0x46];

#[doc = r" SLIP-132 mainnet wrapped-SegWit multisig prefix (`Ypub`)."]
const YPUB_MULTISIG_VERSION: [u8; 4] = [0x02, 0x95, 0xB4, 0x3F];

#[doc = r" SLIP-132 mainnet native-SegWit multisig prefix (`Zpub`)."]
const ZPUB_MULTISIG_VERSION: [u8; 4] = [0x02, 0xAA, 0x7E, 0xD3];

#[doc = r" BIP-32 test-network extended public key prefix (`tpub`)."]
const TPUB_VERSION: [u8; 4] = [0x04, 0x35, 0x87, 0xCF];

#[doc = r" SLIP-132 test-network wrapped-SegWit single-signature prefix (`upub`)."]
const UPUB_VERSION: [u8; 4] = [0x04, 0x4A, 0x52, 0x62];

#[doc = r" SLIP-132 test-network native-SegWit single-signature prefix (`vpub`)."]
const VPUB_VERSION: [u8; 4] = [0x04, 0x5F, 0x1C, 0xF6];

#[doc = r" SLIP-132 test-network wrapped-SegWit multisig prefix (`Upub`)."]
const UPUB_MULTISIG_VERSION: [u8; 4] = [0x02, 0x42, 0x89, 0xEF];

#[doc = r" SLIP-132 test-network native-SegWit multisig prefix (`Vpub`)."]
const VPUB_MULTISIG_VERSION: [u8; 4] = [0x02, 0x57, 0x54, 0x83];

#[doc = r" Canonical extended public key parsed from a BIP-32 or SLIP-132 encoding."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ParsedXpub {
    xpub: Xpub,
    network: NetworkKind,
    implied_script_type: Option<ScriptType>,
}

impl fmt::Debug for ParsedXpub {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ParsedXpub(<redacted>)")
    }
}

impl ParsedXpub {
    #[doc = r" Parses a BIP-32 (`xpub`/`tpub`) or SLIP-132 (`ypub`/`zpub`/`Ypub`/`Zpub`/`upub`/`vpub`/`Upub`/`Vpub`) extended public key."]
    #[doc = r""]
    #[doc = r" SLIP-132 version bytes are normalized to the matching canonical `xpub` or `tpub` prefix"]
    #[doc = r" while preserving the implied network class and any single-signature script type."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DefinitionError::InvalidXpub`] when the input is empty, oversized, fails"]
    #[doc = r" `Base58Check` decoding, has a payload length other than 78 bytes, uses a private or"]
    #[doc = r" unsupported version prefix, or does not encode a valid BIP-32 public key."]
    pub fn parse(encoded: &str) -> Result<Self, DefinitionError> {
        if encoded.is_empty() || encoded.len() > MAX_ENCODED_XPUB_BYTES {
            return Err(DefinitionError::InvalidXpub {
                detail: "encoded extended public key length is out of bounds".to_owned(),
            });
        }
        let mut payload = bitcoin::base58::decode_check(encoded).map_err(|source| {
            DefinitionError::InvalidXpub {
                detail: source.to_string(),
            }
        })?;
        if payload.len() != XPUB_PAYLOAD_LEN {
            return Err(DefinitionError::InvalidXpub {
                detail: format!(
                    "expected {XPUB_PAYLOAD_LEN} payload bytes, got {}",
                    payload.len()
                ),
            });
        }
        let Some((prefix_slice, _)) = payload.split_at_mut_checked(4) else {
            return Err(DefinitionError::InvalidXpub {
                detail: "extended public key payload is shorter than its version prefix".to_owned(),
            });
        };
        let version =
            <[u8; 4]>::try_from(&*prefix_slice).map_err(|source| DefinitionError::InvalidXpub {
                detail: source.to_string(),
            })?;
        let Some((canonical_version, network, implied_script_type)) = map_xpub_version(version)
        else {
            return Err(DefinitionError::InvalidXpub {
                detail: "unsupported extended public key version prefix".to_owned(),
            });
        };
        prefix_slice.copy_from_slice(&canonical_version);
        let xpub = Xpub::decode(&payload).map_err(|source| DefinitionError::InvalidXpub {
            detail: source.to_string(),
        })?;
        Ok(Self {
            xpub,
            network,
            implied_script_type,
        })
    }

    #[doc = r" Returns the canonical BIP-32 extended public key (`xpub` or `tpub`)."]
    #[must_use]
    pub const fn xpub(&self) -> Xpub {
        self.xpub
    }

    #[doc = r" Returns the main or test network class implied by the key's version bytes."]
    #[must_use]
    pub const fn network(&self) -> NetworkKind {
        self.network
    }

    #[doc = r" Returns the single-signature script type implied by `ypub`/`upub` (`ShWpkh`) or `zpub`/`vpub` (`Wpkh`)."]
    #[must_use]
    pub const fn implied_script_type(&self) -> Option<ScriptType> {
        self.implied_script_type
    }
}

impl FromStr for ParsedXpub {
    type Err = DefinitionError;

    fn from_str(encoded: &str) -> Result<Self, Self::Err> {
        Self::parse(encoded)
    }
}

const fn map_xpub_version(version: [u8; 4]) -> Option<([u8; 4], NetworkKind, Option<ScriptType>)> {
    match version {
        XPUB_VERSION | YPUB_MULTISIG_VERSION | ZPUB_MULTISIG_VERSION => {
            Some((XPUB_VERSION, NetworkKind::Main, None))
        }
        YPUB_VERSION => Some((XPUB_VERSION, NetworkKind::Main, Some(ScriptType::ShWpkh))),
        ZPUB_VERSION => Some((XPUB_VERSION, NetworkKind::Main, Some(ScriptType::Wpkh))),
        TPUB_VERSION | UPUB_MULTISIG_VERSION | VPUB_MULTISIG_VERSION => {
            Some((TPUB_VERSION, NetworkKind::Test, None))
        }
        UPUB_VERSION => Some((TPUB_VERSION, NetworkKind::Test, Some(ScriptType::ShWpkh))),
        VPUB_VERSION => Some((TPUB_VERSION, NetworkKind::Test, Some(ScriptType::Wpkh))),
        _ => None,
    }
}

#[doc = r" Script form used to turn an explicitly configured extended public key into a descriptor."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ScriptType {
    #[doc = r" Legacy pay-to-public-key-hash (`pkh`)."]
    Pkh,
    #[doc = r" P2SH-wrapped `SegWit` pay-to-witness-public-key-hash (`sh(wpkh)`)."]
    ShWpkh,
    #[doc = r" Native `SegWit` pay-to-witness-public-key-hash (`wpkh`)."]
    Wpkh,
    #[doc = r" Key-path Taproot (`tr`)."]
    Tr,
}

#[doc = r" Whether an [`XpubSpec`] describes one fixed script or an unhardened series."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum XpubWildcard {
    #[doc = r" Do not append a wildcard."]
    None,
    #[doc = r" Append an unhardened `/*` wildcard."]
    Unhardened,
}

pub(super) fn derivation_exceeds_bip32_depth(
    xpub_depth: u8,
    suffix_length: usize,
    has_wildcard: bool,
) -> bool {
    usize::from(xpub_depth)
        .saturating_add(suffix_length)
        .saturating_add(usize::from(has_wildcard))
        > usize::from(u8::MAX)
}

#[doc = r" Explicit extended-public-key import settings."]
#[doc = r""]
#[doc = r" The suffix is interpreted from the supplied xpub, while the optional key source records the"]
#[doc = r" master fingerprint and complete origin path. No origin or script policy is inferred."]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XpubSpec {
    pub(super) xpub: Xpub,
    pub(super) origin: Option<KeySource>,
    pub(super) suffix: DerivationPath,
    pub(super) script_type: ScriptType,
    pub(super) wildcard: XpubWildcard,
}

impl XpubSpec {
    #[doc = r" Validates an explicit xpub import specification."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error if the suffix contains hardened children, the origin metadata exceeds"]
    #[doc = r" BIP32's maximum depth, or the resulting public derivation would exceed that depth."]
    pub fn try_new(
        xpub: Xpub,
        origin: Option<KeySource>,
        suffix: DerivationPath,
        script_type: ScriptType,
        wildcard: XpubWildcard,
    ) -> Result<Self, DefinitionError> {
        if origin
            .as_ref()
            .is_some_and(|(_, origin_path)| origin_path.len() > usize::from(u8::MAX))
        {
            return Err(DefinitionError::OriginTooDeep);
        }
        if let Some(child) = suffix.into_iter().find(|child| child.is_hardened()) {
            return Err(DefinitionError::PublicHardenedDerivation {
                step: child.to_string(),
            });
        }

        if derivation_exceeds_bip32_depth(
            xpub.depth,
            suffix.len(),
            wildcard == XpubWildcard::Unhardened,
        ) {
            return Err(DefinitionError::PublicDerivationTooDeep);
        }

        Ok(Self {
            xpub,
            origin,
            suffix,
            script_type,
            wildcard,
        })
    }

    #[doc = r" Returns the supplied extended public key."]
    #[must_use]
    pub const fn xpub(&self) -> Xpub {
        self.xpub
    }

    #[doc = r" Returns the supplied master fingerprint and origin path, if any."]
    #[must_use]
    pub const fn origin(&self) -> Option<&KeySource> {
        self.origin.as_ref()
    }

    #[doc = r" Returns the unhardened path interpreted from the xpub."]
    #[must_use]
    pub const fn suffix(&self) -> &DerivationPath {
        &self.suffix
    }

    #[doc = r" Returns the explicitly selected script form."]
    #[must_use]
    pub const fn script_type(&self) -> ScriptType {
        self.script_type
    }

    #[doc = r" Returns whether the generated descriptor has an unhardened wildcard."]
    #[must_use]
    pub const fn wildcard(&self) -> XpubWildcard {
        self.wildcard
    }

    pub(super) fn descriptor(&self) -> Result<Descriptor<DescriptorPublicKey>, DefinitionError> {
        let key = DescriptorPublicKey::XPub(DescriptorXKey {
            origin: self.origin.clone(),
            xkey: self.xpub,
            derivation_path: self.suffix.clone(),
            wildcard: match self.wildcard {
                XpubWildcard::None => Wildcard::None,
                XpubWildcard::Unhardened => Wildcard::Unhardened,
            },
        });
        match self.script_type {
            ScriptType::Pkh => Descriptor::new_pkh(key),
            ScriptType::ShWpkh => Descriptor::new_sh_wpkh(key),
            ScriptType::Wpkh => Descriptor::new_wpkh(key),
            ScriptType::Tr => Descriptor::new_tr(key, None),
        }
        .map_err(|source| DefinitionError::DescriptorConstruction {
            detail: source.to_string(),
        })
    }
}
