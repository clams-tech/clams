#![doc = "Typed mutable decisions pairing two stable source journal lines."]

use clams_journal::decisions::{JournalLine, TransferEndpointFacts, TransferLinkStatus};
use clams_ledger::{AssetId, Timestamp};
use serde::{Deserialize, Serialize};

use super::TransferLinkId;

#[doc = "An asserted correspondence between two source lines."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferLink {
    #[doc = "Stable user-decision identity."]
    pub id: TransferLinkId,
    #[doc = "Departure source journal and line."]
    pub from: JournalLine,
    #[doc = "Arrival source journal and line."]
    pub to: JournalLine,
    #[doc = "Time supplied by the user or application at assertion."]
    pub asserted_at: Timestamp,
}
#[doc = "A retained transfer assertion paired with its status in one current journal read view."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedTransferLink {
    #[doc = "Original durable assertion, including inactive and orphaned endpoints."]
    pub link: TransferLink,
    #[doc = "Pure resolution against current source facts and live decisions."]
    pub status: TransferLinkStatus,
    #[doc = "Current original endpoint facts; missing source lines remain absent."]
    pub endpoints: [Option<TransferEndpointFacts>; 2],
}
#[doc = "A decision write result, including unchanged idempotent repeats."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransferLinkOutcome {
    #[doc = "A link was inserted or deleted."]
    Changed(TransferLink),
    #[doc = "The identical link already existed, or the requested deletion was absent."]
    Unchanged(Option<TransferLink>),
}
#[doc = "Keyset continuation after the last listed transfer link, in link-identity order."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TransferLinkCursor {
    #[doc = "Identity of the last link on the preceding page."]
    pub after_id: TransferLinkId,
}

#[doc = "Whether a transfer link listing returns every link or only inactive ones."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TransferLinkFilter {
    #[doc = "Include both active and inactive retained links."]
    #[default]
    All,
    #[doc = "Include only links whose resolved status is inactive."]
    InactiveOnly,
}

#[doc = "Optional pushdown filters for reading unmatched transfer suggestion candidates."]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransferSuggestionCandidateFilter {
    #[doc = "Optional inclusive lower bound on journal accounting timestamp."]
    pub from: Option<Timestamp>,
    #[doc = "Optional exclusive upper bound on journal accounting timestamp."]
    pub to: Option<Timestamp>,
    #[doc = "Optional asset identities to include; empty includes every asset."]
    pub asset_ids: Vec<AssetId>,
}
