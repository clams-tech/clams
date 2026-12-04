#![doc = r" Comparable identities of the scripts a wallet member watches."]
#![doc = r""]
#![doc = r" Identities are built from derived output scripts, never from how a descriptor is"]
#![doc = r" written, so two members that watch the same scripts share one identity: a multipath"]
#![doc = r" descriptor and its split single-path descriptors, an xpub specification and the"]
#![doc = r" equivalent descriptor, a key written at its parent with a longer path, a key with or"]
#![doc = r" without origin metadata, `sortedmulti` keys in any order, and taproot script trees"]
#![doc = r" whose branches are swapped. Plain `multi` key order changes the script and so the"]
#![doc = r" identity. A ranged member is one derivation chain, identified by its scripts at the"]
#![doc = r" first sampled indexes; a fixed member or address is its one output script. A fixed"]
#![doc = r" script that also lies on a ranged chain is not detected, because finding it would"]
#![doc = r" need an unbounded search of the chain."]

use bitcoin::hashes::{Hash, HashEngine, sha256};
use bitcoin::secp256k1::Secp256k1;
use bitcoin::{Network, Script, ScriptBuf};
use miniscript::Descriptor;
use miniscript::descriptor::DescriptorPublicKey;

use super::DefinitionError;
use super::identity::{input_length_prefixed, network_identity_tag};
use super::members::{MemberSource, WalletMember};

const WATCH_ID_DOMAIN: &[u8] = b"clams/bitcoin-wallet/watch-id";
const WATCH_ID_VERSION: u8 = 1;
#[doc = r" Leading chain indexes whose scripts identify a ranged member; distinct chains"]
#[doc = r" cannot share them without a hash collision."]
const CHAIN_SAMPLE_INDEXES: u32 = 2;

#[doc = r" Whether a watch identity names a derivation chain or one output script."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum WatchKind {
    #[doc = r" An unhardened wildcard chain of output scripts."]
    Chain,
    #[doc = r" One fixed output script."]
    Script,
}

#[doc = r" Network-scoped SHA-256 identity of the scripts one wallet member watches."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WatchIdentity {
    kind: WatchKind,
    digest: sha256::Hash,
}

impl WatchIdentity {
    #[doc = r" Returns whether this identity is a chain or a fixed script."]
    #[must_use]
    pub const fn kind(&self) -> WatchKind {
        self.kind
    }

    #[doc = r" Returns all 32 bytes of the identity digest."]
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        self.digest.as_byte_array()
    }

    fn new(
        network: Network,
        kind: WatchKind,
        scripts: &[&Script],
    ) -> Result<Self, DefinitionError> {
        let tag: &[u8] = match kind {
            WatchKind::Chain => b"chain",
            WatchKind::Script => b"script",
        };
        let mut engine = sha256::Hash::engine();
        engine.input(WATCH_ID_DOMAIN);
        engine.input(&[WATCH_ID_VERSION]);
        input_length_prefixed(&mut engine, network_identity_tag(network))?;
        input_length_prefixed(&mut engine, tag)?;
        for script in scripts {
            input_length_prefixed(&mut engine, script.as_bytes())?;
        }
        Ok(Self {
            kind,
            digest: sha256::Hash::from_engine(engine),
        })
    }
}

static VERIFY_SECP: std::sync::LazyLock<Secp256k1<bitcoin::secp256k1::VerifyOnly>> =
    std::sync::LazyLock::new(Secp256k1::verification_only);

impl WalletMember {
    #[doc = r" Returns the comparable identity of the scripts this member watches."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a derivation error when a sampled script cannot be derived."]
    pub fn watch_identity(&self) -> Result<WatchIdentity, DefinitionError> {
        match &self.source {
            MemberSource::Address(address) => {
                script_identity(self.network, &address.script_pubkey())
            }
            MemberSource::Descriptor(descriptor) => self.descriptor_identity(descriptor),
        }
    }

    fn descriptor_identity(
        &self,
        descriptor: &Descriptor<DescriptorPublicKey>,
    ) -> Result<WatchIdentity, DefinitionError> {
        let sampled = if descriptor.has_wildcard() {
            CHAIN_SAMPLE_INDEXES
        } else {
            1
        };
        let scripts = (0..sampled)
            .map(|index| {
                descriptor
                    .derived_descriptor(&VERIFY_SECP, index)
                    .map(|concrete| concrete.script_pubkey())
                    .map_err(|source| DefinitionError::Derivation {
                        member_id: self.id,
                        index,
                        detail: source.to_string(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let scripts: Vec<&Script> = scripts.iter().map(ScriptBuf::as_script).collect();
        let kind = if descriptor.has_wildcard() {
            WatchKind::Chain
        } else {
            WatchKind::Script
        };
        WatchIdentity::new(self.network, kind, &scripts)
    }
}

fn script_identity(network: Network, script: &Script) -> Result<WatchIdentity, DefinitionError> {
    WatchIdentity::new(network, WatchKind::Script, &[script])
}
