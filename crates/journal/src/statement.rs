#![doc = r" Source-neutral original statements and revisioned interpretations."]

use crate::{
    trade::ManagedTrade,
    transfer::{ManagedMovement, TransferEndpoint},
};
use clams_ledger::Revision;
use serde::{Deserialize, Serialize};
#[doc = r" Immutable file metadata and caller-owned policy binding; the original bytes are read separately."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementArchive {
    #[doc = r" Content identity: lowercase hex SHA-256 over source, wallet, policy and original bytes."]
    pub id: String,
    #[doc = r" Source format identity, without protocol metadata."]
    pub source: String,
    #[doc = r" Caller-owned wallet identity."]
    pub wallet_id: String,
    #[doc = r" Exact application policy required to reproduce interpretation."]
    pub policy_binding: String,
    #[doc = r" Explicit sync time."]
    pub imported_at_millis: i64,
}
#[doc = r" Archive metadata at its immutable commit revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementArchiveRecord {
    #[doc = r" File metadata and binding."]
    pub archive: StatementArchive,
    #[doc = r" Storage revision."]
    pub revision: Revision,
}
#[doc = r" One source row parsed once at import; journals read these and never re-parse the file."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementSourceRow {
    #[doc = r" One-based source row."]
    pub row_number: u64,
    #[doc = r" Whether the row shares an identity with a row of different meaning."]
    pub ambiguous: bool,
    #[doc = r" The importer's typed encoding of the parsed row."]
    pub record: Vec<u8>,
}
#[doc = r" Explicit interpreted availability; review never invents endpoint facts."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum StatementDisposition {
    #[doc = r" Validated managed or ordinary Lightning endpoint facts."]
    Endpoint(TransferEndpoint),
    #[doc = r" Validated managed trade activity, never a transfer endpoint."]
    Trade(ManagedTrade),
    #[doc = r" Validated single-asset managed movement or adjustment, never a transfer endpoint."]
    Movement(ManagedMovement),
    #[doc = "A confirmed Bitcoin transaction retained by the native chain archive."]
    Onchain(StatementBitcoinTransaction),
    #[doc = "A confirmed Liquid transaction retained by the native Liquid chain archive."]
    LiquidChain(String),
    #[doc = r" Retained row requiring review."]
    Review {
        #[doc = r" Bounded explanation."]
        reason: String,
    },
    #[doc = r" Explicitly unavailable source facts."]
    Unavailable {
        #[doc = r" Bounded explanation."]
        reason: String,
    },
}
#[doc = "The native archive transaction and its statement-authorized input facts."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementBitcoinTransaction {
    #[doc = "Transaction recorded by the statement."]
    pub txid: bitcoin::Txid,
    #[doc = "Every non-coinbase previous output in transaction input order."]
    pub inputs: Vec<StatementBitcoinInput>,
}

#[doc = "One exact previous output accepted as evidence for a statement transaction."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementBitcoinInput {
    #[doc = "Output spent by the transaction."]
    pub outpoint: bitcoin::OutPoint,
    #[doc = "Its value and script."]
    pub output: bitcoin::TxOut,
}

#[doc = r" One interpretation with original row provenance."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementEvent {
    #[doc = "Source-backed event identity when known, or archive-local provenance for an unidentified review row."]
    #[doc = "Source-backed keys are independent of accounting classification and revision; archive-local keys cannot establish continuity across source corrections."]
    pub id: String,
    #[doc = r" Immutable original archive identity."]
    pub archive_id: String,
    #[doc = r" One-based source row; absent only for an archive-level review."]
    pub row_number: Option<u64>,
    #[doc = r" Bounded canonical source semantics, independent of row formatting."]
    pub evidence_binding: String,
    #[doc = r" Exact interpreted facts or review state."]
    pub disposition: StatementDisposition,
}
#[doc = r" Immutable interpretation at one commit revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementEventRecord {
    #[doc = r" Source interpretation."]
    pub event: StatementEvent,
    #[doc = r" Storage CAS revision."]
    pub revision: Revision,
}

#[doc = r" One committed interpretation outcome in input request order."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementEventOutcome {
    #[doc = r" Actual current event or generated conflict review identity."]
    pub event_id: String,
    #[doc = r" Whether this application returned a review disposition."]
    pub review: bool,
}

#[doc = r" Maximum original file bytes, the only bound on a statement import."]
pub const MAX_STATEMENT_ORIGINAL_BYTES: usize = 64 * 1024 * 1024;
#[doc = r" Maximum encoded bytes of one statement archive policy binding."]
pub const MAX_STATEMENT_POLICY_BYTES: usize = 32 * 1024;
#[doc = r" Maximum encoded bytes of one event record."]
pub const MAX_STATEMENT_BYTES: usize = 4 * 1024 * 1024;
#[doc = r" Maximum archive identity, source identity, or other non-endpoint statement key."]
pub const MAX_STATEMENT_ARCHIVE_ID_BYTES: usize = 549;
#[doc = r" Maximum statement event identity, including the longest supported endpoint key."]
pub const MAX_STATEMENT_EVENT_ID_BYTES: usize = "lightning:".len()
    + "testnet4".len()
    + ":payment:".len()
    + 36
    + 1
    + crate::transfer::MAX_TRANSFER_ID_BYTES;
