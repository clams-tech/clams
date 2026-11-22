#![doc = "Feeds the Bitcoin journal pipeline from the compact chain archive."]
mod movements;
mod ownership;
mod prevouts;
pub(crate) use prevouts::spent_record;
mod records;
mod scope;
mod status;

pub(crate) use ownership::{asserted, ownership_record};
pub(crate) use records::{
    ChainArchiveRecords, confirmation_payload, row_txid, transaction_records,
};
pub(crate) use scope::{ChainArchiveScope, HistoryCoverage, OwnershipRule};
pub use status::ChainArchiveStatus;

