#![doc = r" Batched public derivation for validated descriptor members."]
#![doc = r""]
#![doc = r" Member construction guarantees that every key is public, carries no hardened"]
#![doc = r" suffix steps, and stays within the BIP32 depth field. Under those guarantees,"]
#![doc = r" deriving each extended key's fixed prefix once per batch leaves only the final"]
#![doc = r" wildcard step to redo per index. The prefix is applied by a single"]
#![doc = r" `DescriptorPublicKey` translator; each index's leaf is then produced by"]
#![doc = r" Miniscript's own `derived_descriptor`, so every script is byte-identical to the"]
#![doc = r" original per-index derivation."]
#![doc = r""]
#![doc = r" No cache or other state persists beyond one derivation call."]

use bitcoin::bip32::DerivationPath;
use bitcoin::secp256k1::{Secp256k1, Verification};
use miniscript::descriptor::{ConversionError, DescriptorPublicKey, DescriptorXKey};
use miniscript::{Descriptor, TranslatePk, Translator};

use super::members::WalletMember;
use super::{DefinitionError, DerivationRange, DerivedScript};

#[doc = r" Derives every extended key to the end of its fixed prefix once, retaining its"]
#[doc = r" origin, key type, and wildcard for the per-index leaf pass."]
#[doc = r""]
#[doc = r" Validated members carry no hardened suffix and stay within the BIP32 depth"]
#[doc = r" field, so a prefix derivation failure is only reachable with a hardened step."]
#[doc = r" Every such failure is reported as [`DefinitionError::PrefixDerivation`] with the"]
#[doc = r" BIP32 cause; the derivation never panics on caller-derived input."]
pub(super) struct PrefixDerivator<'a, C: Verification> {
    secp: &'a Secp256k1<C>,
}

#[doc = r" Failure of the prefix translation pass."]
pub(super) enum PrefixError {
    MultiKey,
    Bip32(bitcoin::bip32::Error),
}

impl<C: Verification> Translator<DescriptorPublicKey, DescriptorPublicKey, PrefixError>
    for PrefixDerivator<'_, C>
{
    fn pk(&mut self, key: &DescriptorPublicKey) -> Result<DescriptorPublicKey, PrefixError> {
        match key {
            DescriptorPublicKey::Single(single) => Ok(DescriptorPublicKey::Single(single.clone())),
            DescriptorPublicKey::XPub(xpub) => Ok(DescriptorPublicKey::XPub(DescriptorXKey {
                origin: xpub.origin.clone(),
                xkey: xpub
                    .xkey
                    .derive_pub(self.secp, &xpub.derivation_path)
                    .map_err(PrefixError::Bip32)?,
                derivation_path: DerivationPath::default(),
                wildcard: xpub.wildcard,
            })),

            DescriptorPublicKey::MultiXPub(_) => Err(PrefixError::MultiKey),
        }
    }

    miniscript::translate_hash_clone!(DescriptorPublicKey, DescriptorPublicKey, PrefixError);
}

#[doc = r" Derives every extended key of a member descriptor to the end of its fixed prefix."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a derivation error attributed to `index`, the first index the caller derives."]
fn derive_prefixes<C: Verification>(
    member: &WalletMember,
    descriptor: &Descriptor<DescriptorPublicKey>,
    secp: &Secp256k1<C>,
    index: u32,
) -> Result<Descriptor<DescriptorPublicKey>, DefinitionError> {
    descriptor
        .translate_pk(&mut PrefixDerivator { secp })
        .map_err(|source| {
            match source.expect_translator_err("a same-key prefix translation has no outer errors")
            {
                PrefixError::MultiKey => DefinitionError::Derivation {
                    member_id: member.id,
                    index,
                    detail: ConversionError::MultiKey.to_string(),
                },
                PrefixError::Bip32(source) => DefinitionError::PrefixDerivation {
                    member_id: member.id,
                    index,
                    detail: source.to_string(),
                },
            }
        })
}

#[doc = r" Derives a bounded batch from one member descriptor."]
#[doc = r""]
#[doc = r" The fixed prefix of every extended key is derived once for the batch, then each"]
#[doc = r" index resolves its wildcard leaf through Miniscript's `derived_descriptor`. Every"]
#[doc = r" script is byte-identical to the original per-index output."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`DefinitionError::Derivation`] attributed to the first index the original"]
#[doc = r" per-index path would have failed at."]
static VERIFY_SECP: std::sync::LazyLock<Secp256k1<bitcoin::secp256k1::VerifyOnly>> =
    std::sync::LazyLock::new(Secp256k1::verification_only);

pub(super) fn derive_descriptor(
    member: &WalletMember,
    descriptor: &Descriptor<DescriptorPublicKey>,
    range: DerivationRange,
) -> Result<Vec<DerivedScript>, DefinitionError> {
    let secp = &*VERIFY_SECP;
    let base = derive_prefixes(member, descriptor, secp, range.start)?;

    let indexes = range.start..range.end;
    let mut scripts = Vec::with_capacity(indexes.size_hint().0);
    for index in indexes {
        let concrete =
            base.derived_descriptor(secp, index)
                .map_err(|source| DefinitionError::Derivation {
                    member_id: member.id,
                    index,
                    detail: source.to_string(),
                })?;
        scripts.push(DerivedScript {
            member_id: member.id,
            index,
            script_pubkey: concrete.script_pubkey(),
            network: member.network,
        });
    }
    Ok(scripts)
}
