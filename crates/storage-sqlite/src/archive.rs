#![doc = r" Per-connection source archive: chain, Lightning, Liquid, NWC, Phoenixd and plugin checkpoints, cursors and full untrimmed provider records retained for offline replay as features and schemas evolve."]

mod chain_checkpoint;
mod chain_counts;
mod chain_history;
mod chain_read;
pub(crate) use chain_read::chain_bytes;
mod chain_validation;
mod chain_write;
pub(crate) use chain_validation::validate as validate_chain_checkpoint;
pub(crate) use chain_write::write_statement_records as write_statement_chain_records;
mod checkpoint_transaction;
mod cln_checkpoint;
mod cln_cursor;
mod cln_read;
mod cln_records;
mod cln_write;
pub(crate) use checkpoint_transaction::CheckpointTransaction;
pub use checkpoint_transaction::CheckpointWrite;
pub use lightning_csv::LightningCsvRecords;
mod connection_policy;
mod cursor;
mod dirty;
mod full_pass;
mod header_read;
mod header_write;
pub(crate) use header_write::HeaderSource;
mod keyed_page;
mod lightning_csv;
mod limits;
mod liquid_checkpoint;
mod liquid_outputs;
pub(crate) mod liquid_read;
mod liquid_write;
pub(crate) use liquid_write::{validate_liquid_checkpoint, write_liquid_records};
mod lnd_chain_rows_read;
mod lnd_channel_flows;
mod lnd_checkpoint;
mod lnd_checkpoint_api;
mod lnd_cursor;
mod lnd_htlc_write;
mod lnd_read;
mod lnd_records;
mod lnd_records_read;
mod lnd_validation;
mod lnd_write;
mod managed_activity_rows;
mod movement_sync;
mod movements;
mod nwc_checkpoint;
mod nwc_read;
mod phoenixd_checkpoint;
mod phoenixd_read;
mod plugin_charge_rows;
mod plugin_checkpoint;
mod plugin_read;
mod plugin_remap;
mod plugin_trade_rows;
mod plugin_transfer_rows;
mod record_movements;
mod source_cursor_read;
mod source_network;
mod write_checkpoint;


pub use chain_checkpoint::{
    BITCOIN_HEADER_BYTES, ChainCheckpoint, ChainHeader, ChainPrevout, ChainTip, ChainTransaction,
    ConnectionTransaction, Coverage, FrontierMember, FrontierUpdate, MAX_CHECKPOINT_ITEMS,
    MAX_CURSOR_BYTES, MAX_FRONTIER_MEMBERS, MAX_SCRIPT_BYTES, ScanCompletion, SourceCursor,
    StopReason, WatchedScript,
};
pub use chain_counts::ChainArchiveCounts;
pub use chain_read::{HistoryBlock, HistoryEntry, MAX_PAGE_ROWS, StoredFrontier};
pub use cln_checkpoint::ClnCheckpoint;
pub use cln_cursor::{
    CLN_CHAIN_MOVE_STREAM, CLN_CHANNEL_MOVE_STREAM, CLN_FORWARD_STREAM, CLN_INVOICE_STREAM,
    CLN_PAYMENT_STREAM, CLN_SYNC_STREAM, CLN_TIP_STREAM, ClnCursor, ClnStream, ClnSyncMark, ClnTip,
};
pub use cln_read::ClnResume;
pub use cln_records::{ClnMove, ClnWalletOutput};
pub use dirty::{ChangedMovement, ConnectionSource, MovementRef, StoredSource};
pub use full_pass::FullPass;
pub use keyed_page::KeyedRows;
pub use liquid_checkpoint::{
    LiquidCheckpoint, LiquidHeader, LiquidOpenedOutput, LiquidTransaction, MAX_LIQUID_HEADER_BYTES,
};
pub use lnd_channel_flows::LndClosedChannelFlows;
pub use lnd_checkpoint::LndCheckpoint;
pub use lnd_cursor::{
    LND_FORWARD_STREAM, LND_INVOICE_STREAM, LND_PAYMENT_STREAM, LND_SYNC_STREAM,
    LND_TRANSACTION_STREAM, LndForwardCursor, LndInvoiceCursor, LndPaymentCursor, LndSyncMark,
    LndTransactionCursor,
};
pub use lnd_read::LndResume;
pub use lnd_records::{
    LndChannel, LndChannelSnapshot, LndChannelState, LndForward, LndForwardState, LndHtlc,
    LndInputAssertion, LndInvoice, LndInvoiceState, LndOutputAssertion, LndPayment,
    LndPaymentState, LndRecordBytes, LndRecordEncoding, LndWalletRow, MAX_LND_PROVIDER_ID_BYTES,
    MAX_LND_RECORD_BYTES,
};
pub(crate) use lnd_records_read::decode_record;
pub use lnd_records_read::{LndRecordKind, StoredLndRecord};
pub use movements::{
    LinkedMovement, LinkedMovementCursor, MovementLinkKind, ONCHAIN_TRANSACTION_ORIGIN,
    PreparedMovement,
};
pub use nwc_checkpoint::{
    MAX_NWC_CHECKPOINT_TRANSACTIONS, MAX_NWC_CURSOR_IDS, MAX_NWC_RECORD_BYTES, NwcBackfill,
    NwcBackfillUpdate, NwcCheckpoint, NwcCursor, NwcDirection, NwcState, NwcTransaction,
};
pub use nwc_read::MAX_NWC_PAGE_ROWS;
pub use phoenixd_checkpoint::{
    MAX_PHOENIXD_CHECKPOINT_PAYMENTS, MAX_PHOENIXD_RECORD_BYTES, PhoenixdCheckpoint,
    PhoenixdCursor, PhoenixdDirection, PhoenixdPayment, PhoenixdProgress, PhoenixdTraversal,
};
pub use phoenixd_read::MAX_PHOENIXD_PAGE_ROWS;
pub use plugin_checkpoint::{PLUGIN_STREAM, PLUGIN_SYNC_STREAM};
pub use plugin_read::{MAX_PLUGIN_PAGE_ROWS, StoredPluginRecord};
pub use plugin_remap::RemapAction;
pub use record_movements::{
    AmpInvoice, LN_CHAIN_MOVE_ORIGIN, LN_CHANNEL_MOVE_ORIGIN, LN_CHANNEL_ORIGIN, LN_FORWARD_ORIGIN,
    LN_INVOICE_ORIGIN, LN_PAYMENT_ORIGIN, NWC_TRANSACTION_ORIGIN, PHOENIXD_PAYMENT_ORIGIN,
    PaymentHashKeyFormat, PaymentHashKeys, RecordKeyOverride, RecordMovementSource,
};
pub(crate) use source_network::{guard_import_network, stored_network, write_network};
