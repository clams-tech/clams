#![doc = "Stable identifiers for user decisions over published journals."]

mod linked_transfer;
mod resolution;
mod suggest;

pub use linked_transfer::{
    LinkedTransferCandidate, LinkedTransferMatch, TransferLinkKey, match_linked_transfers,
};
pub use resolution::{
    BITCOIN_PEG_ASSET_CODES, MAX_STATEMENT_ONCHAIN_SKEW_SECONDS, TransferEndpointFacts,
    TransferEndpointKind, TransferLinkInactive, TransferLinkStatus, TransferTerms,
    is_bitcoin_peg_code, resolve_transfer_link,
};
pub use suggest::{
    DEFAULT_SUGGEST_LIMIT, DEFAULT_SUGGEST_MAX_FEE_BPS, DEFAULT_SUGGEST_WINDOW_SECONDS,
    MAX_SUGGEST_FEE_BPS, MAX_SUGGEST_LIMIT, MAX_SUGGEST_WINDOW_SECONDS, MIN_SUGGEST_LIMIT,
    MIN_SUGGEST_WINDOW_SECONDS, SuggestionSignal, SuggestionTier, TransferSuggestError,
    TransferSuggestPolicy, TransferSuggestion, TransferSuggestionCandidate,
    TransferSuggestionReport, suggest_transfers,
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
