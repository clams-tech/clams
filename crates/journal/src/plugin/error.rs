#![doc = r" Why a plugin page is not a valid checkpoint."]

use clams_ledger::InstrumentError;

use super::checkpoint::{MAX_ACCOUNT_LABEL_BYTES, MAX_PLUGIN_TRADE_CHARGES};
use crate::transfer::managed_balance::MAX_SOURCE_ID_BYTES;

#[doc = r" A plugin page that breaks a bound or a consistency rule; nothing in it may be committed."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum PluginCheckpointError {
    #[doc = r" The page has more of `resource` than its bound."]
    #[error("{resource} limit exceeded: maximum {maximum}, actual {actual}")]
    LimitExceeded {
        #[doc = r" The bounded resource."]
        resource: &'static str,
        #[doc = r" The bound."]
        maximum: usize,
        #[doc = r" The page's amount."]
        actual: usize,
    },
    #[doc = r" A record's provider id is empty or longer than [`MAX_SOURCE_ID_BYTES`]."]
    #[error("a plugin record's provider id must be 1 to {MAX_SOURCE_ID_BYTES} bytes")]
    ProviderId,
    #[doc = r" A record's activity belongs to another connection or carries another provider id."]
    #[error(
        "the activity of plugin record {provider_id} must belong to its connection and carry its provider id"
    )]
    ForeignActivity {
        #[doc = r" The record's provider id."]
        provider_id: String,
    },
    #[doc = r" A trade uses a foreign identity, is an aggregate or has more than one charge."]
    #[error(
        "the trade of plugin record {provider_id} must be one fill with at most one charge and carry its connection and provider id"
    )]
    InvalidTrade {
        #[doc = r" The record's provider id."]
        provider_id: String,
    },
    #[doc = r" A transfer uses a foreign identity or has too many fees."]
    #[error(
        "the transfer of plugin record {provider_id} must carry its connection and provider id and at most {MAX_PLUGIN_TRADE_CHARGES} fees"
    )]
    InvalidTransfer {
        #[doc = r" The record's provider id."]
        provider_id: String,
    },
    #[doc = r" Two records share a provider id."]
    #[error("plugin record {provider_id} appears twice in one checkpoint")]
    DuplicateRecord {
        #[doc = r" The repeated provider id."]
        provider_id: String,
    },
    #[doc = r" A managed account's label is longer than [`MAX_ACCOUNT_LABEL_BYTES`]."]
    #[error(
        "the label of managed account {provider_key} must be at most {MAX_ACCOUNT_LABEL_BYTES} bytes"
    )]
    AccountLabel {
        #[doc = r" The account's provider key."]
        provider_key: String,
    },
    #[doc = r" A managed account's provider key is not a valid instrument key."]
    #[error("invalid managed account: {0}")]
    Account(#[source] InstrumentError),
    #[doc = r" Two managed accounts name the same instrument."]
    #[error("a managed account appears twice in one checkpoint")]
    DuplicateAccount,
}
