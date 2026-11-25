#![doc = r" Connector plugin pages: the plugin's identifier and one validated page of provider records, their managed-balance activities, the connection's managed accounts and the plugin's cursor."]

mod checkpoint;
mod error;
mod id;

pub use checkpoint::{
    MAX_ACCOUNT_LABEL_BYTES, MAX_PLUGIN_CHECKPOINT_ACCOUNTS, MAX_PLUGIN_CHECKPOINT_RECORDS,
    MAX_PLUGIN_CURSOR_BYTES, MAX_PLUGIN_RECORD_BYTES, MAX_PLUGIN_TRADE_CHARGES, ManagedAccount,
    PluginCheckpoint, PluginOutcome, PluginRecord,
};
pub use error::PluginCheckpointError;
pub use id::{MAX_PLUGIN_ID_BYTES, PluginId, PluginIdError};
