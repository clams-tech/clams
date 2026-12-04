#![doc = r" Public Liquid descriptor parsing and bounded derivation."]
use std::fmt;

use elements_miniscript::descriptor::{
    DescriptorPublicKey, DescriptorType, SinglePubKey, Wildcard,
};
use elements_miniscript::{Descriptor, ForEachKey as _, elements as miniscript_elements};

use crate::descriptor::MAX_UNHARDENED_INDEX;
use crate::{DerivationRange, DescriptorError, MAX_DESCRIPTOR_BYTES, ScriptPubkey};

static VERIFY_SECP: std::sync::LazyLock<
    elements_miniscript::bitcoin::secp256k1::Secp256k1<
        elements_miniscript::bitcoin::secp256k1::VerifyOnly,
    >,
> = std::sync::LazyLock::new(elements_miniscript::bitcoin::secp256k1::Secp256k1::verification_only);

type NativeDescriptor = Descriptor<DescriptorPublicKey>;

#[doc = r" Validated public Liquid script definition, without a blinding capability."]
#[doc = r""]
#[doc = r" Accepts the same compressed-key or single-path public-xpub `elwpkh` profile"]
#[doc = r" as [`crate::Slip77Descriptor`]. Explicit canonical serialization is sensitive"]
#[doc = r" wallet information; Debug is redacted. Equality compares the full normalized"]
#[doc = r" definition, including origin metadata, not only the resulting scripts."]
#[doc = r" A definition supplies no network, ownership, or history-coverage authority."]
#[derive(Clone, PartialEq, Eq)]
pub struct PublicDescriptor {
    native: NativeDescriptor,
}

impl PublicDescriptor {
    #[doc = r" Parses a bounded public script descriptor and checks native safety."]
    #[doc = r""]
    #[doc = r" Private spending keys, confidential/view descriptors, unsupported script"]
    #[doc = r" families, multipath and actual hardened derivation are rejected."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a sanitized error for invalid, unsupported, or oversized input."]
    pub fn parse(input: &str) -> Result<Self, DescriptorError> {
        if input.len() > MAX_DESCRIPTOR_BYTES {
            return Err(DescriptorError::DescriptorTooLong);
        }
        let native = input
            .parse::<NativeDescriptor>()
            .map_err(|error| DescriptorError::rejected(&error))?;
        native
            .sanity_check()
            .map_err(|error| DescriptorError::rejected(&error))?;
        Self::from_sane_native(native)
    }

    #[doc = r" Canonical public script descriptor, including its checksum."]
    #[doc = r""]
    #[doc = r" This contains sensitive wallet information. It carries no secret key,"]
    #[doc = r" network identity, authorized range, or ownership assertion."]
    #[must_use]
    pub fn canonical_descriptor(&self) -> String {
        self.native.to_string()
    }

    #[doc = r" Whether the definition has one unhardened wildcard."]
    #[must_use]
    pub fn is_ranged(&self) -> bool {
        self.native.has_wildcard()
    }

    #[doc = r" Derives scripts for one explicitly bounded half-open range."]
    #[doc = r""]
    #[doc = r" Fixed definitions accept only `0..1`. A miss outside this finite range"]
    #[doc = r" does not establish external ownership or complete wallet discovery."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for a fixed descriptor's invalid scope or native"]
    #[doc = r" public derivation failure."]
    pub fn derive(
        &self,
        range: DerivationRange,
    ) -> Result<Vec<DerivedPublicScript>, DescriptorError> {
        if !self.is_ranged() && (range.start() != 0 || range.end_exclusive() != 1) {
            return Err(DescriptorError::FixedDescriptorRange);
        }
        (range.start()..range.end_exclusive())
            .map(|index| {
                Ok(DerivedPublicScript {
                    index,
                    script_pubkey: derive_script(&self.native, index)?,
                })
            })
            .collect()
    }

    pub(crate) fn from_sane_native(native: NativeDescriptor) -> Result<Self, DescriptorError> {
        validate_profile(&native)?;
        Ok(Self { native })
    }

    pub(crate) fn derive_script(&self, index: u32) -> Result<ScriptPubkey, DescriptorError> {
        derive_script(&self.native, index)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for PublicDescriptor {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.canonical_descriptor())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for PublicDescriptor {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text: String = serde::Deserialize::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

impl fmt::Debug for PublicDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PublicDescriptor([redacted])")
    }
}

#[doc = r" An index and public script derived without a blinding capability."]
#[doc = r""]
#[doc = r" This carries no blinding public key and cannot open a confidential output."]
#[doc = r" Its accessors deliberately expose sensitive public wallet information."]
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DerivedPublicScript {
    index: u32,
    script_pubkey: ScriptPubkey,
}

impl DerivedPublicScript {
    #[doc = r" Caller-selected derivation index."]
    #[must_use]
    pub const fn index(&self) -> u32 {
        self.index
    }

    #[doc = r" Encoded Elements script pubkey."]
    #[must_use]
    pub const fn script_pubkey(&self) -> &ScriptPubkey {
        &self.script_pubkey
    }

    pub(crate) fn into_parts(self) -> (u32, ScriptPubkey) {
        (self.index, self.script_pubkey)
    }
}

impl fmt::Debug for DerivedPublicScript {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DerivedPublicScript([redacted])")
    }
}

fn validate_profile(descriptor: &NativeDescriptor) -> Result<(), DescriptorError> {
    if descriptor.desc_type() != DescriptorType::Wpkh {
        return Err(DescriptorError::UnsupportedScript);
    }
    let mut result = Ok(());
    descriptor.for_each_key(|key| {
        result = validate_script_key(key);
        result.is_ok()
    });
    result?;

    if descriptor.to_string().len() > MAX_DESCRIPTOR_BYTES {
        return Err(DescriptorError::DescriptorTooLong);
    }
    Ok(())
}

fn derive_script(
    descriptor: &NativeDescriptor,
    index: u32,
) -> Result<ScriptPubkey, DescriptorError> {
    if index >= MAX_UNHARDENED_INDEX || (!descriptor.has_wildcard() && index != 0) {
        return Err(DescriptorError::IndexOutsideScope);
    }

    let mut derived_key = Err(DescriptorError::DerivationFailed);
    descriptor.for_each_key(|key| {
        derived_key = derive_public_key(key, index);
        false
    });
    let derived_key = derived_key?;
    let script = miniscript_elements::Address::p2wpkh(
        &derived_key,
        None,
        &miniscript_elements::AddressParams::ELEMENTS,
    )
    .script_pubkey();
    Ok(ScriptPubkey::new(script.as_bytes().to_vec()))
}

fn compressed_single_key(
    key: &SinglePubKey,
) -> Result<&elements_miniscript::bitcoin::PublicKey, DescriptorError> {
    match key {
        SinglePubKey::FullKey(key) if key.compressed => Ok(key),
        SinglePubKey::FullKey(_) | SinglePubKey::XOnly(_) => {
            Err(DescriptorError::UnsupportedScriptKey)
        }
    }
}

fn validate_script_key(key: &DescriptorPublicKey) -> Result<(), DescriptorError> {
    match key {
        DescriptorPublicKey::Single(single) => compressed_single_key(&single.key).map(|_key| ()),
        DescriptorPublicKey::XPub(xpub)
            if xpub.wildcard == Wildcard::Hardened
                || xpub
                    .derivation_path
                    .as_ref()
                    .iter()
                    .any(elements_miniscript::bitcoin::bip32::ChildNumber::is_hardened) =>
        {
            Err(DescriptorError::HardenedDerivation)
        }
        DescriptorPublicKey::XPub(_) => Ok(()),
        DescriptorPublicKey::MultiXPub(_) => Err(DescriptorError::MultipathDescriptor),
    }
}

fn derive_public_key(
    key: &DescriptorPublicKey,
    index: u32,
) -> Result<elements_miniscript::bitcoin::PublicKey, DescriptorError> {
    match key {
        DescriptorPublicKey::Single(single) => compressed_single_key(&single.key).copied(),
        DescriptorPublicKey::XPub(xpub) => {
            let path = match xpub.wildcard {
                Wildcard::None => xpub.derivation_path.clone(),
                Wildcard::Unhardened => xpub.derivation_path.clone().into_child(
                    elements_miniscript::bitcoin::bip32::ChildNumber::from_normal_idx(index)
                        .or(Err(DescriptorError::ChildIndex))?,
                ),
                Wildcard::Hardened => return Err(DescriptorError::HardenedDerivation),
            };
            let derived = xpub
                .xkey
                .derive_pub(&VERIFY_SECP, &path)
                .or(Err(DescriptorError::PublicDerivation))?;
            Ok(elements_miniscript::bitcoin::PublicKey::new(
                derived.public_key,
            ))
        }
        DescriptorPublicKey::MultiXPub(_) => Err(DescriptorError::MultipathDescriptor),
    }
}
