#![doc = r" Liquid SLIP-77 confidential descriptor parsing and bounded script derivation."]
use elements::Script;
use elements::secp256k1_zkp::PublicKey;
use elements_miniscript::confidential::{
    Descriptor as ConfidentialDescriptor, Key, slip77::MasterBlindingKey,
};
use elements_miniscript::descriptor::DescriptorPublicKey;
use elements_miniscript::elements as miniscript_elements;
use elements_miniscript::elements::hashes::{Hash as _, HashEngine as _, Hmac, HmacEngine, sha256};

use crate::public::{DerivedPublicScript, PublicDescriptor};

mod error;
mod rejection;

pub use error::DescriptorError;
pub use rejection::DescriptorRejection;

#[doc = r" Maximum accepted UTF-8 descriptor length before parsing."]
pub const MAX_DESCRIPTOR_BYTES: usize = 16 * 1024;
#[doc = r" Maximum scripts derived by one call."]
pub const MAX_DERIVATIONS: u32 = 1_000;
pub(super) const MAX_UNHARDENED_INDEX: u32 = 1 << 31;

static SECP: std::sync::LazyLock<
    miniscript_elements::secp256k1_zkp::Secp256k1<miniscript_elements::secp256k1_zkp::All>,
> = std::sync::LazyLock::new(miniscript_elements::secp256k1_zkp::Secp256k1::new);

type NativeDescriptor = ConfidentialDescriptor<DescriptorPublicKey>;

#[doc = r" A validated half-open derivation range."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DerivationRange {
    start: u32,
    end_exclusive: u32,
}

impl DerivationRange {
    #[doc = r" Validates a nonempty half-open range of at most [`MAX_DERIVATIONS`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a typed error for an empty, reversed, hardened, or oversized"]
    #[doc = r" range."]
    pub fn new(start: u32, end_exclusive: u32) -> Result<Self, DescriptorError> {
        if start >= MAX_UNHARDENED_INDEX || end_exclusive > MAX_UNHARDENED_INDEX {
            return Err(DescriptorError::HardenedIndex);
        }
        let count = end_exclusive
            .checked_sub(start)
            .ok_or(DescriptorError::InvalidRange)?;
        if count == 0 {
            return Err(DescriptorError::InvalidRange);
        }
        if count > MAX_DERIVATIONS {
            return Err(DescriptorError::TooManyDerivations);
        }
        Ok(Self {
            start,
            end_exclusive,
        })
    }

    #[doc = r" First included derivation index."]
    #[must_use]
    pub const fn start(self) -> u32 {
        self.start
    }

    #[doc = r" First excluded derivation index."]
    #[must_use]
    pub const fn end_exclusive(self) -> u32 {
        self.end_exclusive
    }
}

#[doc = r" Raw Elements locking script bytes."]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ScriptPubkey(Vec<u8>);

impl ScriptPubkey {
    #[doc = r" Wraps raw locking script bytes."]
    #[must_use]
    pub const fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    #[doc = r" Borrows the raw script bytes."]
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    #[doc = r" Consumes this wrapper and returns the raw script bytes."]
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

#[doc = r" Compressed 33-byte SLIP-77 public blinding key."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlindingPublicKey([u8; 33]);

impl BlindingPublicKey {
    #[doc = r" Parses a compressed 33-byte secp256k1 public key slice."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DescriptorError::InvalidBlindingPublicKey`] if `bytes` is not a"]
    #[doc = r" valid compressed public key."]
    pub fn try_from_slice(bytes: &[u8]) -> Result<Self, DescriptorError> {
        let key = PublicKey::from_slice(bytes)
            .map_err(|error| DescriptorError::InvalidBlindingPublicKey(error.to_string()))?;
        Ok(Self(key.serialize()))
    }

    #[doc = r" Borrows the 33-byte compressed SEC1 encoding."]
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 33] {
        &self.0
    }

    #[doc = r" Returns the 33-byte compressed SEC1 encoding."]
    #[must_use]
    pub const fn to_bytes(self) -> [u8; 33] {
        self.0
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for BlindingPublicKey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for BlindingPublicKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes: Vec<u8> = serde::Deserialize::deserialize(deserializer)?;
        Self::try_from_slice(&bytes).map_err(serde::de::Error::custom)
    }
}

#[doc = r" One public derivation result."]
#[doc = r""]
#[doc = r" Its script and blinding key are public wallet information and remain"]
#[doc = r" sensitive even though they do not grant spending authority."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DerivedScript {
    index: u32,
    script_pubkey: ScriptPubkey,
    blinding_public_key: BlindingPublicKey,
}

impl DerivedScript {
    #[doc = r" Derivation index selected by the caller."]
    #[must_use]
    pub const fn index(&self) -> u32 {
        self.index
    }

    #[doc = r" Encoded Elements script pubkey."]
    #[must_use]
    pub const fn script_pubkey(&self) -> &ScriptPubkey {
        &self.script_pubkey
    }

    #[doc = r" Public SLIP-77 blinding key for this script."]
    #[must_use]
    pub const fn blinding_public_key(&self) -> &BlindingPublicKey {
        &self.blinding_public_key
    }
}

#[doc = r" Runtime SLIP-77 viewing capability for one supported public descriptor."]
#[doc = r""]
#[doc = r" The wrapper intentionally has no `Clone`, `Debug`, `Display`, serialization,"]
#[doc = r" or raw descriptor/master-key accessor. The input must be a native"]
#[doc = r" `ct(slip77(...),elwpkh(...))` descriptor with a compressed public key or one"]
#[doc = r" single-path public xpub. It has no network or wallet identity."]
pub struct Slip77Descriptor {
    public: PublicDescriptor,
    master_key: MasterBlindingKey,
}

impl Slip77Descriptor {
    #[doc = r" Parses and validates the bounded first supported descriptor profile."]
    #[doc = r""]
    #[doc = r" Errors are deliberately sanitized and never contain supplied material."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a sanitized error when parsing, native safety checks, or the"]
    #[doc = r" supported SLIP-77/`elwpkh` profile rejects the input."]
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
        let master_key = match native.key {
            Key::Slip77(key) => key,
            Key::Bare(_) | Key::View(_) => return Err(DescriptorError::UnsupportedBlindingKey),
        };
        let public = PublicDescriptor::from_sane_native(native.descriptor)?;
        Ok(Self { public, master_key })
    }

    #[doc = r" Parses a single-path or BIP-389 multipath confidential SLIP-77 descriptor,"]
    #[doc = r" returning one [`Slip77Descriptor`] per expanded branch."]
    #[doc = r""]
    #[doc = r" Errors are deliberately sanitized and never contain supplied material."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a sanitized error when parsing, native safety checks, or the supported"]
    #[doc = r" SLIP-77 descriptor profile rejects the input."]
    pub fn parse_all(input: &str) -> Result<Vec<Self>, DescriptorError> {
        if input.len() > MAX_DESCRIPTOR_BYTES {
            return Err(DescriptorError::DescriptorTooLong);
        }
        let native = input
            .parse::<NativeDescriptor>()
            .map_err(|error| DescriptorError::rejected(&error))?;
        native
            .sanity_check()
            .map_err(|error| DescriptorError::rejected(&error))?;
        let master_key = match native.key {
            Key::Slip77(key) => key,
            Key::Bare(_) | Key::View(_) => return Err(DescriptorError::UnsupportedBlindingKey),
        };
        let branches = PublicDescriptor::from_sane_native_all(native.descriptor)?;
        Ok(branches
            .into_iter()
            .map(|public| Self { public, master_key })
            .collect())
    }

    #[doc = r" Canonical public script descriptor, including its checksum."]
    #[doc = r""]
    #[doc = r" This excludes the SLIP-77 master but is still sensitive wallet data."]
    #[must_use]
    pub fn public_descriptor(&self) -> String {
        self.public.canonical_descriptor()
    }

    #[doc = r" Public script definition with no viewing or spending capability."]
    #[doc = r""]
    #[doc = r" The result can be compared with a separately parsed persisted definition."]
    #[doc = r" Equality binds the exact canonical definition, including origin metadata;"]
    #[doc = r" it does not prove ownership or bind a network or authorized range."]
    #[must_use]
    pub fn public_definition(&self) -> PublicDescriptor {
        self.public.clone()
    }

    #[doc = r" Whether derivation requires an explicit index."]
    #[must_use]
    pub fn is_ranged(&self) -> bool {
        self.public.is_ranged()
    }

    #[doc = r" Derives a bounded set of scripts and public blinding keys."]
    #[doc = r""]
    #[doc = r" Fixed descriptors accept only `0..1`; they are never repeated under"]
    #[doc = r" arbitrary indexes."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a sanitized error when the range is outside descriptor scope or"]
    #[doc = r" native public/SLIP-77 derivation fails."]
    pub fn derive(&self, range: DerivationRange) -> Result<Vec<DerivedScript>, DescriptorError> {
        self.public
            .derive(range)?
            .into_iter()
            .map(|derived| self.with_blinding_key(derived))
            .collect()
    }

    fn with_blinding_key(
        &self,
        derived: DerivedPublicScript,
    ) -> Result<DerivedScript, DescriptorError> {
        let (index, script_pubkey) = derived.into_parts();
        let native_script = Script::from(script_pubkey.as_bytes().to_vec());
        let blinding_public_key = self.blinding_public_key_for(&native_script)?;
        Ok(DerivedScript {
            index,
            script_pubkey,
            blinding_public_key,
        })
    }

    pub(crate) fn derive_script(&self, index: u32) -> Result<Script, DescriptorError> {
        self.public
            .derive_script(index)
            .map(|script| Script::from(script.into_bytes()))
    }

    fn blinding_public_key_for(
        &self,
        script: &Script,
    ) -> Result<BlindingPublicKey, DescriptorError> {
        let native_script = miniscript_elements::Script::from(script.as_bytes().to_vec());
        let native_private_key = slip77_private_key(&self.master_key, &native_script)?;
        let native_public_key = miniscript_elements::secp256k1_zkp::PublicKey::from_secret_key(
            &SECP,
            &native_private_key,
        );
        let key = PublicKey::from_slice(&native_public_key.serialize())
            .or(Err(DescriptorError::DerivationFailed))?;
        Ok(BlindingPublicKey(key.serialize()))
    }

    pub(crate) fn private_key_for(
        &self,
        script: &Script,
    ) -> Result<elements::secp256k1_zkp::SecretKey, DescriptorError> {
        let native_script = miniscript_elements::Script::from(script.as_bytes().to_vec());
        let native_key = slip77_private_key(&self.master_key, &native_script)?;
        elements::secp256k1_zkp::SecretKey::from_slice(&native_key.secret_bytes())
            .or(Err(DescriptorError::DerivationFailed))
    }
}

fn slip77_private_key(
    master: &elements_miniscript::confidential::slip77::MasterBlindingKey,
    script: &miniscript_elements::Script,
) -> Result<miniscript_elements::secp256k1_zkp::SecretKey, DescriptorError> {
    let mut engine = HmacEngine::<sha256::Hash>::new(master.as_bytes());
    engine.input(script.as_bytes());
    secret_key_from_hmac(Hmac::from_engine(engine).to_byte_array())
}

fn secret_key_from_hmac(
    scalar: [u8; 32],
) -> Result<miniscript_elements::secp256k1_zkp::SecretKey, DescriptorError> {
    miniscript_elements::secp256k1_zkp::SecretKey::from_slice(&scalar)
        .or(Err(DescriptorError::InvalidSlip77Derivation))
}

