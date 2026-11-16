#![doc = r" One page of plugin sync: provider records with their activities, the connection's managed accounts and the plugin's cursor, with the bounds and consistency rules a page must meet."]

use std::collections::BTreeSet;

use clams_ledger::{ConnectionId, Instrument, InstrumentKind};

use super::error::PluginCheckpointError;
use crate::transfer::managed_balance::{
    MAX_SOURCE_ID_BYTES, ManagedAccountKind, ManagedBalanceActivity,
};

#[doc = r" Maximum provider records in a single plugin checkpoint."]
pub const MAX_PLUGIN_CHECKPOINT_RECORDS: usize = 10_000;

#[doc = r" Maximum managed accounts in a single plugin checkpoint."]
pub const MAX_PLUGIN_CHECKPOINT_ACCOUNTS: usize = 1_000;

#[doc = r" Maximum bytes of one plugin record."]
pub const MAX_PLUGIN_RECORD_BYTES: usize = 256 * 1024;

#[doc = r" Maximum bytes of a managed account's label."]
pub const MAX_ACCOUNT_LABEL_BYTES: usize = 256;

#[doc = r" Maximum bytes of a plugin's cursor; storage's source cursor bound must admit it."]
pub const MAX_PLUGIN_CURSOR_BYTES: usize = 65_536;

#[doc = r" One provider record as the plugin last returned it, with the activity the plugin mapped it to."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginRecord {
    #[doc = r" The provider's identifier for the record, unique within the connection."]
    pub provider_id: String,
    #[doc = r" The provider's bytes as returned."]
    pub record: Vec<u8>,
    #[doc = r" The plugin mapping version that produced `activity`."]
    pub mapping_version: u32,
    #[doc = r" The record's activity, keyed by `provider_id`; `None` when the record is archive-only or"]
    #[doc = r" the provider deleted it, which removes any stored activity and keeps the record."]
    pub activity: Option<ManagedBalanceActivity>,
}

#[doc = r" One deposit or credit account of the connection as the provider reports it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedAccount {
    #[doc = r" The provider's account identifier, the instrument's provider key."]
    pub provider_key: String,
    #[doc = r" Whether the account is a `deposit_account` or a `credit_account` instrument."]
    pub kind: ManagedAccountKind,
    #[doc = r" The provider's display name; the latest answer overwrites the stored label."]
    pub label: Option<String>,
}

#[doc = r" Everything one page of plugin sync commits at once."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginCheckpoint {
    #[doc = r" The plugin connection the page belongs to."]
    pub connection_id: ConnectionId,
    #[doc = r" Managed accounts to upsert as the connection's instruments."]
    pub accounts: Vec<ManagedAccount>,
    #[doc = r" Records to insert or overwrite with the provider's latest answer."]
    pub records: Vec<PluginRecord>,
    #[doc = r" The plugin's opaque cursor after this page."]
    pub cursor: Vec<u8>,
}

impl PluginCheckpoint {
    #[doc = r" Checks every bound and consistency rule of the page and returns the managed accounts'"]
    #[doc = r" instruments in the order of [`Self::accounts`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects over-bound or repeated records and accounts, an activity that does not match its"]
    #[doc = r" record, an over-long label or invalid account key, and an over-long cursor."]
    pub fn validate(&self) -> Result<Vec<Instrument>, PluginCheckpointError> {
        check_bound(
            "source cursor bytes",
            MAX_PLUGIN_CURSOR_BYTES,
            self.cursor.len(),
        )?;
        check_bound(
            "plugin checkpoint records",
            MAX_PLUGIN_CHECKPOINT_RECORDS,
            self.records.len(),
        )?;
        check_bound(
            "plugin checkpoint accounts",
            MAX_PLUGIN_CHECKPOINT_ACCOUNTS,
            self.accounts.len(),
        )?;
        let mut seen = BTreeSet::new();
        for record in &self.records {
            validate_record(self.connection_id, record)?;
            if !seen.insert(record.provider_id.as_str()) {
                return Err(PluginCheckpointError::DuplicateRecord {
                    provider_id: record.provider_id.clone(),
                });
            }
        }
        let instruments = self
            .accounts
            .iter()
            .map(|account| instrument(self.connection_id, account))
            .collect::<Result<Vec<_>, _>>()?;
        if instruments.iter().collect::<BTreeSet<_>>().len() != instruments.len() {
            return Err(PluginCheckpointError::DuplicateAccount);
        }
        Ok(instruments)
    }
}

const fn check_bound(
    resource: &'static str,
    maximum: usize,
    actual: usize,
) -> Result<(), PluginCheckpointError> {
    if actual > maximum {
        return Err(PluginCheckpointError::LimitExceeded {
            resource,
            maximum,
            actual,
        });
    }
    Ok(())
}

fn validate_record(
    connection: ConnectionId,
    record: &PluginRecord,
) -> Result<(), PluginCheckpointError> {
    if record.provider_id.is_empty() || record.provider_id.len() > MAX_SOURCE_ID_BYTES {
        return Err(PluginCheckpointError::ProviderId);
    }
    check_bound(
        "plugin record bytes",
        MAX_PLUGIN_RECORD_BYTES,
        record.record.len(),
    )?;
    if let Some(activity) = &record.activity
        && (activity.connection() != connection || activity.source_event_id() != record.provider_id)
    {
        return Err(PluginCheckpointError::ForeignActivity {
            provider_id: record.provider_id.clone(),
        });
    }
    Ok(())
}

fn instrument(
    connection: ConnectionId,
    account: &ManagedAccount,
) -> Result<Instrument, PluginCheckpointError> {
    let kind = match account.kind {
        ManagedAccountKind::Deposit => InstrumentKind::DepositAccount,
        ManagedAccountKind::Credit => InstrumentKind::CreditAccount,
    };
    if account
        .label
        .as_ref()
        .is_some_and(|label| label.len() > MAX_ACCOUNT_LABEL_BYTES)
    {
        return Err(PluginCheckpointError::AccountLabel {
            provider_key: account.provider_key.clone(),
        });
    }
    Instrument::try_new(connection, kind, account.provider_key.as_bytes())
        .map_err(PluginCheckpointError::Account)
}
