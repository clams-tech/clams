#![doc = r" Descriptors."]

use super::DefinitionError;
use super::xpub::derivation_exceeds_bip32_depth;
use bitcoin::Network;
use miniscript::descriptor::{DescriptorPublicKey, DescriptorXKey, Wildcard};
use miniscript::{Descriptor, ForEachKey, TranslatePk, Translator};

pub(super) fn validate_descriptor_network_and_derivation(
    network: Network,
    position: usize,
    descriptor: &Descriptor<DescriptorPublicKey>,
) -> Result<(), DefinitionError> {
    let expected = bitcoin::NetworkKind::from(network);
    let mut failure = None;
    descriptor.for_each_key(|key| {
        failure = validate_descriptor_key(expected, position, key).err();
        failure.is_none()
    });
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn validate_descriptor_key(
    expected: bitcoin::NetworkKind,
    position: usize,
    key: &DescriptorPublicKey,
) -> Result<(), DefinitionError> {
    let (actual, hardened, too_deep) = match key {
        DescriptorPublicKey::Single(_) => return Ok(()),
        DescriptorPublicKey::XPub(xpub) => (
            xpub.xkey.network,
            xpub.wildcard == Wildcard::Hardened || key.has_hardened_step(),
            derivation_exceeds_bip32_depth(
                xpub.xkey.depth,
                xpub.derivation_path.len(),
                xpub.wildcard != Wildcard::None,
            ),
        ),
        DescriptorPublicKey::MultiXPub(xpub) => {
            let mut too_deep = false;
            for path in xpub.derivation_paths.paths() {
                if derivation_exceeds_bip32_depth(
                    xpub.xkey.depth,
                    path.len(),
                    xpub.wildcard != Wildcard::None,
                ) {
                    too_deep = true;
                    break;
                }
            }
            (
                xpub.xkey.network,
                xpub.wildcard == Wildcard::Hardened || key.has_hardened_step(),
                too_deep,
            )
        }
    };
    if actual != expected {
        return Err(DefinitionError::XpubNetworkMismatch {
            position,
            expected: expected.into(),
            actual: actual.into(),
        });
    }
    if hardened {
        return Err(DefinitionError::DescriptorHardenedDerivation { position });
    }
    if too_deep {
        return Err(DefinitionError::DescriptorPublicDerivationTooDeep { position });
    }
    Ok(())
}

pub(super) fn descriptor_expansion_count(
    descriptor: &Descriptor<DescriptorPublicKey>,
    position: usize,
) -> Result<usize, DefinitionError> {
    let mut path_count = None;
    let all_match = descriptor.for_each_key(|key| match key {
        DescriptorPublicKey::MultiXPub(xpub) => {
            let current = xpub.derivation_paths.paths().len();
            match path_count {
                None => {
                    path_count = Some(current);
                    true
                }
                Some(expected) => expected == current,
            }
        }
        DescriptorPublicKey::Single(_) | DescriptorPublicKey::XPub(_) => true,
    });
    if !all_match {
        return Err(DefinitionError::DescriptorExpansion {
            position,
            detail: miniscript::Error::MultipathDescLenMismatch.to_string(),
        });
    }
    Ok(path_count.unwrap_or(1))
}

pub(super) struct PathSelector(pub(super) usize);

impl Translator<DescriptorPublicKey, DescriptorPublicKey, miniscript::Error> for PathSelector {
    fn pk(&mut self, key: &DescriptorPublicKey) -> Result<DescriptorPublicKey, miniscript::Error> {
        match key {
            DescriptorPublicKey::Single(_) | DescriptorPublicKey::XPub(_) => Ok(key.clone()),
            DescriptorPublicKey::MultiXPub(xpub) => {
                let path = xpub
                    .derivation_paths
                    .paths()
                    .get(self.0)
                    .ok_or(miniscript::Error::MultipathDescLenMismatch)?;
                Ok(DescriptorPublicKey::XPub(DescriptorXKey {
                    origin: xpub.origin.clone(),
                    xkey: xpub.xkey,
                    derivation_path: path.clone(),
                    wildcard: xpub.wildcard,
                }))
            }
        }
    }

    miniscript::translate_hash_clone!(DescriptorPublicKey, DescriptorPublicKey, miniscript::Error);
}

pub(super) fn expand_descriptor(
    descriptor: Descriptor<DescriptorPublicKey>,
    position: usize,
    expansion_count: usize,
) -> Result<Vec<Descriptor<DescriptorPublicKey>>, DefinitionError> {
    if !descriptor.is_multipath() {
        return Ok(vec![descriptor]);
    }

    let mut expanded = Vec::with_capacity(expansion_count);
    for path_index in 0..expansion_count {
        let single = descriptor
            .translate_pk(&mut PathSelector(path_index))
            .map_err(|source| DefinitionError::DescriptorExpansion {
                position,
                detail: source.flatten().to_string(),
            })?;
        expanded.push(single);
    }
    Ok(expanded)
}
