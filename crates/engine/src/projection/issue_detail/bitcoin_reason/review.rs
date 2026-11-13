#![doc = "Typed reasons retained by Bitcoin outcomes before their display projection."]

use clams_bitcoin::archive::ArchiveEvidence;
pub(crate) use clams_core::bitcoin::processing::BitcoinGroupReview as GroupReview;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum RoutingReview {
    LimitExceeded {
        limit: String,
        maximum: usize,
    },
    EmptyGroup,
    ScopeMismatch,
    UnmappedSource {
        evidence: ArchiveEvidence,
    },
    DifferentTransaction {
        evidence: ArchiveEvidence,
    },
    DifferentTransactionBytes,
    ReusedEvidence {
        evidence: ArchiveEvidence,
    },
    MalformedNative {
        evidence: ArchiveEvidence,
    },
    IncompleteChannelIndex,
    FundingOutputMismatch {
        outpoint: String,
    },
    ClosingAnchorWithoutFundingSpend {
        outpoint: String,
    },
    ConflictingChannelRecords {
        outpoint: String,
    },
    SpecializedPurpose {
        purpose: String,
    },
    MissingChannelEvidence {
        funding_outpoint: String,
        missing: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum ConclusionReason {
    Group(GroupReview),
    Routing(Vec<RoutingReview>),
    Skipped(clams_journal::bitcoin::SkipReason),
    ChannelSkipped(clams_journal::channel::ChannelSkipReason),
    Funding(clams_core::funding::FundingReview),
    Closing(clams_core::closing::ClosingReview),
    Lifecycle(LifecycleRoutingReview),
    NodeWallet(NodeWalletReviews),
    #[serde(skip_deserializing)]
    Failed(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum LifecycleRoutingReview {
    MultipleLifecycleApplications,
    FundingClaimParentNotRetained,
}

#[doc = r" Review codes of the node-wallet issues that hold a transaction for review."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NodeWalletReviews {
    pub(crate) node_reviews: Vec<String>,
}
