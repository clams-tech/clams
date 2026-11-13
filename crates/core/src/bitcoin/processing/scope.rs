#![doc = "Bitcoin processing scope."]
use bitcoin::Network;
use clams_bitcoin::{EvidenceRef, WalletSources};
use clams_ledger::TimeRange;
use std::sync::Arc;

#[doc = r" Identity, wallet mapping, and coverage interval of an immutable evidence view."]
#[doc = r""]
#[doc = r" `snapshot` identifies the exact revision, including ownership and purpose"]
#[doc = r" assertions. Callers must use a new reference after any input changes. This is"]
#[doc = r" a caller assertion, not an authentication or storage mechanism. Evidence"]
#[doc = r" needed for decisions (including competing spends) may lie outside `range`."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitcoinProcessingScope {
    pub(super) inner: Arc<BitcoinScopeData>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct BitcoinScopeData {
    pub(super) snapshot: EvidenceRef,
    pub(super) network: Network,
    pub(super) sources: WalletSources,
    pub(super) range: TimeRange,
}

impl BitcoinProcessingScope {
    #[doc = r" Describes a caller-established snapshot and its requested report interval."]
    #[must_use]
    pub fn new(
        snapshot: EvidenceRef,
        network: Network,
        sources: WalletSources,
        range: TimeRange,
    ) -> Self {
        Self {
            inner: Arc::new(BitcoinScopeData {
                snapshot,
                network,
                sources,
                range,
            }),
        }
    }

    #[doc = r" Returns the immutable snapshot's audit reference."]
    #[must_use]
    pub fn snapshot(&self) -> &EvidenceRef {
        &self.inner.snapshot
    }

    #[doc = r" Returns the network shared by all transaction groups in this run."]
    #[must_use]
    pub fn network(&self) -> Network {
        self.inner.network
    }

    #[doc = r" Returns every observing source and its logical wallet in this scope."]
    #[must_use]
    pub fn sources(&self) -> &WalletSources {
        &self.inner.sources
    }

    #[doc = r" Returns the interval for which source coverage is asserted."]
    #[must_use]
    pub fn range(&self) -> TimeRange {
        self.inner.range
    }
}
