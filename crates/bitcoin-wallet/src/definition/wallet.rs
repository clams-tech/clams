#![doc = r" Wallet."]

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::str::FromStr;

use super::{
    DefinitionError, DefinitionLimits, WalletMember, XpubSpec, check_encoded_len,
    descriptor_expansion_count, expand_descriptor, validate_descriptor_network_and_derivation,
};
use bitcoin::address::NetworkUnchecked;
use bitcoin::secp256k1::{All, Secp256k1};
use bitcoin::{Address, Network};
use miniscript::Descriptor;
use miniscript::descriptor::DescriptorPublicKey;

static ALL_SECP: std::sync::LazyLock<Secp256k1<All>> = std::sync::LazyLock::new(Secp256k1::new);

#[doc = r" A network-specific, sorted and deduplicated collection of wallet members."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletDefinition {
    pub(super) network: Network,
    pub(super) members: Vec<WalletMember>,
}

impl WalletDefinition {
    #[doc = r" Parses public descriptors, validates any supplied checksums, and structurally expands"]
    #[doc = r" BIP389 multipath keys into stable single-path members."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for empty or oversized input, invalid or secret descriptors, incompatible"]
    #[doc = r" xpub networks, publicly unreachable hardened paths, or excessive multipath expansion."]
    pub fn from_descriptors(
        network: Network,
        descriptors: &[&str],
        limits: DefinitionLimits,
    ) -> Result<Self, DefinitionError> {
        if descriptors.is_empty() {
            return Err(DefinitionError::EmptyDefinition);
        }
        if descriptors.len() > limits.members {
            return Err(DefinitionError::TooManyMembers {
                requested: descriptors.len(),
                max: limits.members,
            });
        }

        let mut members = Vec::new();
        for (position, encoded) in descriptors.iter().enumerate() {
            let descriptor = parse_public_descriptor(&ALL_SECP, position, encoded, limits)?;
            validate_descriptor_network_and_derivation(network, position, &descriptor)?;
            let expanded =
                expand_descriptor_members(network, position, descriptor, members.len(), limits)?;
            members.extend(expanded);
        }
        Self::from_members(network, members)
    }

    #[doc = r" Parses fixed addresses and verifies each against the explicit network."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for empty or oversized input, malformed addresses, or addresses invalid"]
    #[doc = r" for `network`."]
    pub fn from_addresses(
        network: Network,
        addresses: &[&str],
        limits: DefinitionLimits,
    ) -> Result<Self, DefinitionError> {
        if addresses.is_empty() {
            return Err(DefinitionError::EmptyDefinition);
        }
        if addresses.len() > limits.members {
            return Err(DefinitionError::TooManyMembers {
                requested: addresses.len(),
                max: limits.members,
            });
        }

        let members = addresses
            .iter()
            .enumerate()
            .map(|(position, encoded)| {
                check_encoded_len(encoded, limits)?;
                let unchecked =
                    Address::<NetworkUnchecked>::from_str(encoded).map_err(|source| {
                        DefinitionError::InvalidAddress {
                            position,
                            detail: source.to_string(),
                        }
                    })?;
                let address = unchecked.require_network(network).map_err(|source| {
                    DefinitionError::InvalidAddress {
                        position,
                        detail: source.to_string(),
                    }
                })?;
                WalletMember::from_address(network, address)
            })
            .collect::<Result<Vec<_>, DefinitionError>>()?;
        Self::from_members(network, members)
    }

    #[doc = r" Converts explicit xpub specifications into validated descriptor members."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for empty or oversized input, a generated descriptor over the byte limit,"]
    #[doc = r" an incompatible xpub network, or descriptor construction failure."]
    pub fn from_xpub_specs(
        network: Network,
        specs: &[XpubSpec],
        limits: DefinitionLimits,
    ) -> Result<Self, DefinitionError> {
        if specs.is_empty() {
            return Err(DefinitionError::EmptyDefinition);
        }
        if specs.len() > limits.members {
            return Err(DefinitionError::TooManyMembers {
                requested: specs.len(),
                max: limits.members,
            });
        }

        let mut members = Vec::with_capacity(specs.len());
        for (position, spec) in specs.iter().enumerate() {
            let descriptor = spec.descriptor()?;
            check_encoded_len(&format!("{descriptor:#}"), limits)?;
            validate_descriptor_network_and_derivation(network, position, &descriptor)?;
            members.push(WalletMember::from_descriptor(network, descriptor)?);
        }
        Self::from_members(network, members)
    }

    #[doc = r" Returns the explicit Bitcoin network shared by every member."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns members ordered by stable identity."]
    #[must_use]
    pub fn members(&self) -> &[WalletMember] {
        &self.members
    }

    #[doc = r" Returns the number of unique members."]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.members.len()
    }

    #[doc = r" Reports whether the definition contains no members."]
    #[doc = r""]
    #[doc = r" Validated definitions are never empty."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    #[doc = r" Returns the single BIP-329 abbreviated output descriptor origin shared by every member, if any."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`DefinitionError::DescriptorConstruction`] if descriptor key translation fails."]
    pub fn bip329_origin(&self) -> Result<Option<String>, DefinitionError> {
        WalletMember::shared_bip329_origin(&self.members)
    }

    pub(super) fn from_members(
        network: Network,
        members: Vec<WalletMember>,
    ) -> Result<Self, DefinitionError> {
        let mut unique = BTreeMap::new();
        for member in members {
            match unique.entry(member.id) {
                Entry::Vacant(entry) => {
                    entry.insert(member);
                }
                Entry::Occupied(entry) if entry.get().source == member.source => {}
                Entry::Occupied(_) => return Err(DefinitionError::MemberIdCollision),
            }
        }
        Ok(Self {
            network,
            members: unique.into_values().collect(),
        })
    }
}

pub(super) fn parse_public_descriptor(
    secp: &Secp256k1<All>,
    position: usize,
    encoded: &str,
    limits: DefinitionLimits,
) -> Result<Descriptor<DescriptorPublicKey>, DefinitionError> {
    check_encoded_len(encoded, limits)?;
    let (descriptor, secrets) = Descriptor::<DescriptorPublicKey>::parse_descriptor(secp, encoded)
        .map_err(|source| DefinitionError::InvalidDescriptor {
            position,
            detail: source.to_string(),
        })?;
    if !secrets.is_empty() {
        return Err(DefinitionError::SecretKey { position });
    }
    Ok(descriptor)
}

fn expand_descriptor_members(
    network: Network,
    position: usize,
    descriptor: Descriptor<DescriptorPublicKey>,
    current_member_count: usize,
    limits: DefinitionLimits,
) -> Result<Vec<WalletMember>, DefinitionError> {
    let expansion_count = descriptor_expansion_count(&descriptor, position)?;
    let requested = current_member_count.saturating_add(expansion_count);
    if requested > limits.members {
        return Err(DefinitionError::TooManyMembers {
            requested,
            max: limits.members,
        });
    }
    let expanded = expand_descriptor(descriptor, position, expansion_count)?;
    debug_assert_eq!(
        expanded.len(),
        expansion_count,
        "descriptor expansion matches its validated cardinality"
    );
    expanded
        .into_iter()
        .map(|descriptor| WalletMember::from_descriptor(network, descriptor))
        .collect()
}
