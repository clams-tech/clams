#![doc = r" Xpub."]

use super::DefinitionError;
use bitcoin::bip32::{DerivationPath, KeySource, Xpub};
use miniscript::Descriptor;
use miniscript::descriptor::{DescriptorPublicKey, DescriptorXKey, Wildcard};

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
