#![doc = r" Sources."]

use super::{OwnershipError, SourceId};
use clams_ledger::ConnectionId;

#[doc = r" Resource limits applied while constructing wallet and ownership indexes."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnershipLimits {
    pub(super) sources: usize,
    pub(super) claims: usize,
    pub(super) script_bytes: usize,
}

impl OwnershipLimits {
    #[doc = r" Constructs nonzero ownership input limits."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`OwnershipError::ZeroLimit`] when any limit is zero."]
    pub const fn try_new(
        sources: usize,
        claims: usize,
        script_bytes: usize,
    ) -> Result<Self, OwnershipError> {
        if sources == 0 {
            return Err(OwnershipError::ZeroLimit {
                limit: "max_sources",
            });
        }
        if claims == 0 {
            return Err(OwnershipError::ZeroLimit {
                limit: "max_claims",
            });
        }
        if script_bytes == 0 {
            return Err(OwnershipError::ZeroLimit {
                limit: "max_script_bytes",
            });
        }
        Ok(Self {
            sources,
            claims,
            script_bytes,
        })
    }

    #[doc = r" Returns the maximum number of submitted source mappings."]
    #[must_use]
    pub const fn max_sources(self) -> usize {
        self.sources
    }

    #[doc = r" Returns the maximum number of submitted ownership claims."]
    #[must_use]
    pub const fn max_claims(self) -> usize {
        self.claims
    }

    #[doc = r" Returns the maximum serialized length of one claimed script."]
    #[must_use]
    pub const fn max_script_bytes(self) -> usize {
        self.script_bytes
    }
}

impl Default for OwnershipLimits {
    fn default() -> Self {
        Self {
            sources: 1_024,
            claims: 100_000,
            script_bytes: 10_000,
        }
    }
}

#[doc = r" A source and the logical wallet whose ownership it can assert."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceWallet {
    pub(super) source: SourceId,
    pub(super) wallet: ConnectionId,
}

impl SourceWallet {
    #[doc = r" Associates a source with one logical wallet."]
    #[must_use]
    pub const fn new(source: SourceId, wallet: ConnectionId) -> Self {
        Self { source, wallet }
    }

    #[doc = r" Returns the observation source."]
    #[must_use]
    pub const fn source(&self) -> &SourceId {
        &self.source
    }

    #[doc = r" Returns the logical wallet."]
    #[must_use]
    pub const fn wallet(&self) -> ConnectionId {
        self.wallet
    }
}

#[doc = r" Canonical source-to-logical-wallet mappings."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalletSources {
    pub(super) sources: Vec<SourceWallet>,
    pub(super) wallets: Vec<ConnectionId>,
}

impl WalletSources {
    #[doc = r" Validates and canonicalizes source mappings."]
    #[doc = r""]
    #[doc = r" Repeated identical mappings are idempotent. A source mapped to different"]
    #[doc = r" logical wallets is rejected."]
    #[doc = r""]
    #[doc = r" Several sources may map to one logical wallet; their evidence stays distinct."]
    #[doc = r""]
    #[doc = r" ```"]
    #[doc = r" use clams_bitcoin::{OwnershipLimits, SourceId, SourceWallet, WalletSources};"]
    #[doc = r""]
    #[doc = r#" let wallet = "00000000-0000-4000-8000-000000000001".parse()?;"#]
    #[doc = r#" let descriptor = SourceId::try_new("savings-descriptor")?;"#]
    #[doc = r#" let node = SourceId::try_new("node-savings-wallet")?;"#]
    #[doc = r" let sources = WalletSources::try_new("]
    #[doc = r"     vec!["]
    #[doc = r"         SourceWallet::new(descriptor.clone(), wallet),"]
    #[doc = r"         SourceWallet::new(node.clone(), wallet),"]
    #[doc = r"     ],"]
    #[doc = r"     OwnershipLimits::default(),"]
    #[doc = r" )?;"]
    #[doc = r" assert_eq!(sources.wallets(), &[wallet]);"]
    #[doc = r" assert_eq!(sources.wallet_for(&node), sources.wallet_for(&descriptor));"]
    #[doc = r" # Ok::<(), Box<dyn std::error::Error>>(())"]
    #[doc = r" ```"]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`OwnershipError`] for an empty or oversized source set, or for"]
    #[doc = r" conflicting mappings for the same source."]
    pub fn try_new(
        mut sources: Vec<SourceWallet>,
        limits: OwnershipLimits,
    ) -> Result<Self, OwnershipError> {
        if sources.is_empty() {
            return Err(OwnershipError::EmptySources);
        }
        if sources.len() > limits.sources {
            return Err(OwnershipError::TooManySources {
                actual: sources.len(),
                maximum: limits.sources,
            });
        }

        sources.sort_unstable();
        for (first, second) in sources.iter().zip(sources.iter().skip(1)) {
            if first.source == second.source && first.wallet != second.wallet {
                return Err(OwnershipError::ConflictingSourceWallets {
                    source_id: first.source.clone(),
                    first: first.wallet,
                    second: second.wallet,
                });
            }
        }
        sources.dedup();

        let mut wallets: Vec<_> = sources.iter().map(SourceWallet::wallet).collect();
        wallets.sort_unstable();
        wallets.dedup();

        Ok(Self { sources, wallets })
    }

    #[doc = r" Returns the logical wallet mapped to `source`."]
    #[must_use]
    pub fn wallet_for(&self, source: &SourceId) -> Option<ConnectionId> {
        let first_candidate = self
            .sources
            .partition_point(|mapping| mapping.source < *source);
        self.sources
            .get(first_candidate)
            .filter(|mapping| mapping.source == *source)
            .map(SourceWallet::wallet)
    }

    #[doc = r" Returns sorted, deduplicated logical wallets in scope."]
    #[must_use]
    pub fn wallets(&self) -> &[ConnectionId] {
        &self.wallets
    }

    #[doc = r" Returns canonical source mappings sorted by source and wallet."]
    #[must_use]
    pub fn sources(&self) -> &[SourceWallet] {
        &self.sources
    }
}
