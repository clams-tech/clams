#![doc = r" Watched source kinds and the watched source set."]

use std::fmt;

use super::{
    ConnectionSettings, Deserialize, MAX_WALLET_DEFINITIONS, Serialize, StorageError, invalid,
};

#[doc = r" Whether a watched source is a derivation chain or one fixed output script."]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum WatchedSourceKind {
    #[doc = r" An unhardened wildcard chain of output scripts."]
    Chain,
    #[doc = r" One fixed output script."]
    Script,
}

#[doc = r" The application-computed, network-scoped identity of scripts one connection watches."]
#[doc = r""]
#[doc = r" Storage treats the digest as opaque: equal digests watch the same scripts."]
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchedSource {
    kind: WatchedSourceKind,
    digest: [u8; 32],
}

impl WatchedSource {
    #[doc = r" Wraps one watch identity digest."]
    #[must_use]
    pub const fn new(kind: WatchedSourceKind, digest: [u8; 32]) -> Self {
        Self { kind, digest }
    }

    #[doc = r" Returns whether this source is a chain or a fixed script."]
    #[must_use]
    pub const fn kind(&self) -> WatchedSourceKind {
        self.kind
    }

    #[doc = r" Returns the opaque identity digest."]
    #[must_use]
    pub const fn digest(&self) -> &[u8; 32] {
        &self.digest
    }
}

impl fmt::Debug for WatchedSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WatchedSource")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

#[doc = r" The sorted, distinct, nonempty set of sources one wallet or address connection watches."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WatchedSources(Vec<WatchedSource>);

impl WatchedSources {
    #[doc = r" Most sources one connection may watch: one per expanded wallet member."]
    pub const MAX: usize = MAX_WALLET_DEFINITIONS;

    #[doc = r" Sorts and deduplicates the sources a connection's settings watch."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty set or more than [`Self::MAX`] distinct sources."]
    pub fn try_new(sources: impl IntoIterator<Item = WatchedSource>) -> Result<Self, StorageError> {
        let mut sources: Vec<WatchedSource> = sources.into_iter().collect();
        sources.sort_unstable();
        sources.dedup();
        let watched = Self(sources);
        watched.validate()?;
        Ok(watched)
    }

    #[doc = r" Checks that the set is nonempty, bounded, sorted and distinct."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty, oversized, unsorted or duplicated set."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.0.is_empty() || self.0.len() > Self::MAX {
            return Err(invalid("watched sources must contain 1..=1024 entries"));
        }
        if self
            .0
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if left >= right))
        {
            return Err(invalid("watched sources must be sorted and distinct"));
        }
        Ok(())
    }

    #[doc = r" Iterates the sources in their canonical order."]
    pub fn iter(&self) -> impl Iterator<Item = &WatchedSource> {
        self.0.iter()
    }

    #[doc = r" Returns the number of distinct sources."]
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[doc = r" Reports whether the set is empty; a validated set never is."]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[doc = r" Whether settings watch Bitcoin scripts and so must carry their watched sources."]
#[must_use]
pub const fn watches_bitcoin_scripts(settings: &ConnectionSettings) -> bool {
    match settings {
        ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::BitcoinAddress(_) => true,
        ConnectionSettings::Nwc(_)
        | ConnectionSettings::CoreLn(_)
        | ConnectionSettings::Lnd(_)
        | ConnectionSettings::Phoenixd(_)
        | ConnectionSettings::LiquidDescriptor(_)
        | ConnectionSettings::Plugin(_)
        | ConnectionSettings::Custom(_) => false,
    }
}
