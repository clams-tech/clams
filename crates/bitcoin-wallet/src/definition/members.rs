#![doc = r" Members."]

use super::derivation::derive_descriptor;
use super::{
    DefinitionError, DefinitionLimits, DerivationRange, DerivedScript, MemberId,
    abbreviate_bip329_origin, member_id,
};
use bitcoin::{Address, Network};
use miniscript::Descriptor;
use miniscript::descriptor::DescriptorPublicKey;

#[doc = r" One validated descriptor path or fixed address in a wallet definition."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletMember {
    pub(super) id: MemberId,
    pub(super) network: Network,
    pub(super) canonical: String,
    pub(super) source: MemberSource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MemberSource {
    Descriptor(Box<Descriptor<DescriptorPublicKey>>),
    Address(Address),
}

impl WalletMember {
    #[doc = r" Returns the stable identity of this member."]
    #[must_use]
    pub const fn id(&self) -> MemberId {
        self.id
    }

    #[doc = r" Returns the explicit network of this member."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Reports whether this member contains an unhardened wildcard."]
    #[must_use]
    pub fn is_ranged(&self) -> bool {
        matches!(&self.source, MemberSource::Descriptor(descriptor) if descriptor.has_wildcard())
    }

    #[doc = r" Returns the canonical descriptor, or `None` for a fixed-address member."]
    #[must_use]
    pub fn descriptor(&self) -> Option<String> {
        match &self.source {
            MemberSource::Descriptor(descriptor) => Some(descriptor.to_string()),
            MemberSource::Address(_) => None,
        }
    }

    #[doc = r" Returns the BIP-329 abbreviated output descriptor origin when every key carries BIP-32 key origin metadata."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`DefinitionError::DescriptorConstruction`] if descriptor key translation fails."]
    pub fn bip329_origin(&self) -> Result<Option<String>, DefinitionError> {
        match &self.source {
            MemberSource::Descriptor(descriptor) => abbreviate_bip329_origin(descriptor),
            MemberSource::Address(_) => Ok(None),
        }
    }

    #[doc = r" Returns the single BIP-329 abbreviated output descriptor origin shared by every supplied member, if any."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`DefinitionError::DescriptorConstruction`] if descriptor key translation fails."]
    pub fn shared_bip329_origin<'a>(
        members: impl IntoIterator<Item = &'a Self>,
    ) -> Result<Option<String>, DefinitionError> {
        let mut iter = members.into_iter();
        let Some(first_member) = iter.next() else {
            return Ok(None);
        };
        let Some(first) = first_member.bip329_origin()? else {
            return Ok(None);
        };
        for member in iter {
            if member.bip329_origin()?.as_deref() != Some(first.as_str()) {
                return Ok(None);
            }
        }
        Ok(Some(first))
    }

    #[doc = r" Returns the checked fixed address, or `None` for a descriptor member."]
    #[must_use]
    pub fn address(&self) -> Option<&str> {
        match &self.source {
            MemberSource::Descriptor(_) => None,
            MemberSource::Address(_) => Some(&self.canonical),
        }
    }

    #[doc = r" Returns the canonical identity material without its domain and network framing."]
    #[must_use]
    pub fn canonical_definition(&self) -> &str {
        &self.canonical
    }

    #[doc = r" Derives a bounded batch of scripts."]
    #[doc = r""]
    #[doc = r" Fixed descriptors and fixed addresses accept only `[0, 1)`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error if the range exceeds the batch limit, a fixed member receives a range"]
    #[doc = r" other than `[0, 1)`, or public derivation fails."]
    pub fn derive(
        &self,
        range: DerivationRange,
        limits: DefinitionLimits,
    ) -> Result<Vec<DerivedScript>, DefinitionError> {
        if range.len() > limits.derivation_batch {
            return Err(DefinitionError::DerivationBatchTooLarge {
                requested: range.len(),
                max: limits.derivation_batch,
            });
        }
        if !self.is_ranged() && (range.start != 0 || range.end != 1) {
            return Err(DefinitionError::FixedMemberRange {
                start: range.start,
                end: range.end,
            });
        }

        match &self.source {
            MemberSource::Address(address) => Ok(vec![DerivedScript {
                member_id: self.id,
                index: 0,
                script_pubkey: address.script_pubkey(),
                network: self.network,
            }]),
            MemberSource::Descriptor(descriptor) => derive_descriptor(self, descriptor, range),
        }
    }

    pub(super) fn from_descriptor(
        network: Network,
        descriptor: Descriptor<DescriptorPublicKey>,
    ) -> Result<Self, DefinitionError> {
        let canonical = format!("{descriptor:#}");
        let id = member_id(network, b"descriptor", &canonical)?;
        Ok(Self {
            id,
            network,
            canonical,
            source: MemberSource::Descriptor(Box::new(descriptor)),
        })
    }

    pub(super) fn from_address(
        network: Network,
        address: Address,
    ) -> Result<Self, DefinitionError> {
        let canonical = address.to_string();
        let id = member_id(network, b"address", &canonical)?;
        Ok(Self {
            id,
            network,
            canonical,
            source: MemberSource::Address(address),
        })
    }
}
