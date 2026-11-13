#![doc = r" Claims."]

use super::EvidenceRef;
use bitcoin::{Network, OutPoint, ScriptBuf};
use clams_ledger::ConnectionId;

#[doc = r" The Bitcoin object to which an ownership assertion applies."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OwnershipTarget {
    #[doc = r" A transaction output identified by transaction ID and output index."]
    OutPoint(OutPoint),
    #[doc = r" A serialized Bitcoin output script."]
    Script(ScriptBuf),
}

#[doc = r" An explicit assertion about the logical wallet mapped to a source."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OwnershipAssertion {
    #[doc = r" The target belongs to the source's mapped logical wallet."]
    Owned,
    #[doc = r" The target does not belong to the source's mapped logical wallet."]
    NotOwned,
}

#[doc = r" One evidenced ownership assertion."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OwnershipClaim {
    pub(super) network: Network,
    pub(super) target: OwnershipTarget,
    pub(super) evidence: EvidenceRef,
    pub(super) assertion: OwnershipAssertion,
}

impl OwnershipClaim {
    #[doc = r" Constructs an ownership claim from validated evidence."]
    #[must_use]
    pub const fn new(
        network: Network,
        target: OwnershipTarget,
        evidence: EvidenceRef,
        assertion: OwnershipAssertion,
    ) -> Self {
        Self {
            network,
            target,
            evidence,
            assertion,
        }
    }

    #[doc = r" Returns the network asserted by the source or preserved from derivation."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the target of this assertion."]
    #[must_use]
    pub const fn target(&self) -> &OwnershipTarget {
        &self.target
    }

    #[doc = r" Returns the evidence for this assertion."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }

    #[doc = r" Returns the ownership assertion."]
    #[must_use]
    pub const fn assertion(&self) -> OwnershipAssertion {
        self.assertion
    }
}

#[doc = r" The resolved relationship between a Bitcoin output and wallet scope."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedOwnership {
    #[doc = r" The output belongs to this logical wallet."]
    Owned(ConnectionId),
    #[doc = r" Every logical wallet in scope explicitly excluded the output."]
    OutsideScope,
    #[doc = r" Available evidence does not establish ownership or complete exclusion."]
    Unknown,
}

#[doc = r" The deterministic result of combining matching ownership claims."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnershipResolution {
    #[doc = r" The claims produce a non-conflicting answer."]
    Resolved {
        #[doc = r" The resolved ownership relationship."]
        ownership: ResolvedOwnership,
        #[doc = r" Sorted, deduplicated evidence considered by the resolution."]
        evidence: Vec<EvidenceRef>,
    },
    #[doc = r" The claims contain incompatible assertions."]
    Conflict {
        #[doc = r" All sorted, deduplicated claims considered by the resolution."]
        claims: Vec<OwnershipClaim>,
    },
}
