#![doc = r" Identity."]

use std::fmt;

use super::DefinitionError;
use bitcoin::hashes::{Hash, HashEngine, sha256};
use bitcoin::{Network, Script, ScriptBuf};
pub(super) const MEMBER_ID_DOMAIN: &[u8] = b"clams/bitcoin-wallet/member-id";

pub(super) const MEMBER_ID_VERSION: u8 = 1;

#[doc = r" Stable SHA-256 identity of one canonical, single-path wallet member."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MemberId(pub(super) sha256::Hash);

impl MemberId {
    #[doc = r" Returns all 32 bytes of the identity digest."]
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_byte_array()
    }
}

impl fmt::Display for MemberId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[doc = r" One script derived from a validated wallet member."]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DerivedScript {
    pub(super) member_id: MemberId,
    pub(super) index: u32,
    pub(super) script_pubkey: ScriptBuf,
    pub(super) network: Network,
}

impl DerivedScript {
    #[doc = r" Returns the wallet member that produced this script."]
    #[must_use]
    pub const fn member_id(&self) -> MemberId {
        self.member_id
    }

    #[doc = r" Returns the member-local derivation index."]
    #[must_use]
    pub const fn index(&self) -> u32 {
        self.index
    }

    #[doc = r" Returns the derived output script."]
    #[must_use]
    pub fn script_pubkey(&self) -> &Script {
        &self.script_pubkey
    }

    #[doc = r" Returns the definition's explicit Bitcoin network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }
}

pub(super) fn member_id(
    network: Network,
    kind: &[u8],
    canonical: &str,
) -> Result<MemberId, DefinitionError> {
    let mut engine = sha256::Hash::engine();
    engine.input(MEMBER_ID_DOMAIN);
    engine.input(&[MEMBER_ID_VERSION]);
    input_length_prefixed(&mut engine, network_identity_tag(network))?;
    input_length_prefixed(&mut engine, kind)?;
    input_length_prefixed(&mut engine, canonical.as_bytes())?;
    Ok(MemberId(sha256::Hash::from_engine(engine)))
}

pub(super) const fn network_identity_tag(network: Network) -> &'static [u8] {
    match network {
        Network::Bitcoin => b"bitcoin",
        Network::Testnet => b"testnet3",
        Network::Testnet4 => b"testnet4",
        Network::Signet => b"signet",
        Network::Regtest => b"regtest",
    }
}

pub(super) fn input_length_prefixed(
    engine: &mut sha256::HashEngine,
    bytes: &[u8],
) -> Result<(), DefinitionError> {
    let length = u64::try_from(bytes.len()).or(Err(DefinitionError::IdentityFieldTooLong))?;
    engine.input(&length.to_be_bytes());
    engine.input(bytes);
    Ok(())
}
