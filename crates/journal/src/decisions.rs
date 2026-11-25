#![doc = "Stable identifiers for user decisions over published journals."]

mod resolution;
mod txid_link;

pub use resolution::{
    MAX_STATEMENT_ONCHAIN_SKEW_SECONDS, TransferEndpointFacts, TransferEndpointKind,
    TransferLinkInactive, TransferLinkStatus, TransferTerms, resolve_transfer_link,
};
pub use txid_link::{
    TXID_LINK_KEY_PREFIX, TxidTransferCandidate, TxidTransferMatch, match_txid_transfers,
    parse_txid_link_key, txid_link_key,
};

use std::fmt;

use clams_ledger::{JournalId, LineId};

#[doc = "One original journal posting selected by its retained identities."]
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct JournalLine {
    #[doc = "The published journal identity."]
    pub journal_id: JournalId,
    #[doc = "The original posting line identity."]
    pub line_id: LineId,
}

#[doc = "Which side of the asserted correspondence contains a source line."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    #[doc = "The debit principal counterleg of the sending journal."]
    Departure,
    #[doc = "The credit principal counterleg of the receiving journal."]
    Arrival,
}

impl fmt::Display for TransferDirection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Departure => "departure",
            Self::Arrival => "arrival",
        })
    }
}
