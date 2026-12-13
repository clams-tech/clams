#![doc = r" Validates what a plugin returns into managed-balance activities, trades, transfers, session state, rotated credentials and a plugin checkpoint, or rejects all of it."]

mod activity;
mod transfer;

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::plugin::{
    MAX_PLUGIN_CHECKPOINT_RECORDS, MAX_PLUGIN_RECORD_BYTES, ManagedAccount, PluginCheckpoint,
    PluginId, PluginOutcome, PluginRecord,
};
use clams_journal::trade::ManagedTrade;
use clams_journal::transfer::managed_balance::{MAX_SOURCE_ID_BYTES, ManagedBalanceActivity};
use clams_ledger::{AssetId, ConnectionId, Timestamp};

use crate::error::{PluginError, plugin_text, redacted};
use crate::input::{Credential, MAX_ROTATED_CREDENTIAL_BYTES, MAX_SESSION_STATE_BYTES};
use crate::wit;
use activity::account_kind;

#[doc = r" A catalogue asset a plugin may name by code: its identity and precision in the book."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogueAsset {
    #[doc = r" The book's asset."]
    pub id: AssetId,
    #[doc = r" The asset's catalogue precision; every leg amount must be at exactly this precision."]
    pub precision: u8,
}

impl CatalogueAsset {
    #[doc = r" Constructs a catalogue asset descriptor from its identity and decimal precision."]
    #[must_use]
    pub const fn new(id: AssetId, precision: u8) -> Self {
        Self { id, precision }
    }
}

#[doc = r" A validated connector record outcome, preserving `Delete` and sub-second activity timestamps."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    #[doc = r" The record has no current accounting facts."]
    ArchiveOnly,
    #[doc = r" The provider cancelled, reversed, or deleted the event."]
    Delete,
    #[doc = r" A balanced managed-account activity with its full millisecond timestamp."]
    Activity {
        #[doc = r" The validated managed-balance activity (stored at whole-second journal precision)."]
        activity: ManagedBalanceActivity,
        #[doc = r" The exact activity timestamp preserving sub-second milliseconds."]
        occurred_at: Timestamp,
    },
    #[doc = r" One settled exchange fill with optional network and managed-account context."]
    Trade {
        #[doc = r" The validated managed trade."]
        trade: ManagedTrade,
        #[doc = r" Optional settlement network context."]
        network: Option<String>,
        #[doc = r" Optional provider account key for the trade."]
        managed_account: Option<String>,
    },
    #[doc = r" One settled deposit or withdrawal with optional managed-account context."]
    Transfer {
        #[doc = r" The validated managed transfer endpoint."]
        transfer: clams_journal::transfer::ManagedTransferEndpoint,
        #[doc = r" Optional provider account key for the transfer."]
        managed_account: Option<String>,
    },
}

impl Outcome {
    #[doc = r" Converts non-deleted outcomes into [`PluginOutcome`], returning `None` for [`Outcome::Delete`]."]
    #[must_use]
    pub fn into_plugin_outcome(self) -> Option<PluginOutcome> {
        match self {
            Self::ArchiveOnly => Some(PluginOutcome::ArchiveOnly),
            Self::Delete => None,
            Self::Activity { activity, .. } => Some(PluginOutcome::Activity(activity)),
            Self::Trade { trade, .. } => Some(PluginOutcome::Trade(trade)),
            Self::Transfer { transfer, .. } => Some(PluginOutcome::Transfer(transfer)),
        }
    }
}

#[doc = r" One validated page: the checkpoint to commit, deleted record ids, sub-second activity times, ephemeral session state, optional rotated credential, and whether the plugin is done or needs a full resync."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    #[doc = r" Accounts, retained records with their facts, and the cursor, ready to commit in one transaction."]
    pub checkpoint: PluginCheckpoint,
    #[doc = r" Provider record identifiers whose outcome was [`Outcome::Delete`]."]
    pub deleted: Vec<String>,
    #[doc = r" Exact millisecond timestamps for [`Outcome::Activity`] records keyed by `provider_id`."]
    pub activity_times: BTreeMap<String, Timestamp>,
    #[doc = r" Optional settlement network context for [`Outcome::Trade`] records keyed by `provider_id`."]
    pub trade_networks: BTreeMap<String, String>,
    #[doc = r" Optional provider managed-account keys for trade or transfer records keyed by `provider_id`."]
    pub managed_accounts: BTreeMap<String, String>,
    #[doc = r" The plugin has no further page for this sync."]
    pub done: bool,
    #[doc = r" The plugin's cursor is no longer usable and the connection must resync in full."]
    pub full_resync_required: bool,
    #[doc = r" Optional ephemeral in-memory state to pass to the next page of this sync."]
    pub session_state: Option<Vec<u8>>,
    #[doc = r" Optional rotated credential to persist atomically with this checkpoint."]
    pub updated_credential: Option<Credential>,
}

impl Page {
    #[doc = r" Returns the exact millisecond activity timestamp for `provider_id`, when present."]
    #[must_use]
    pub fn activity_occurred_at(&self, provider_id: &str) -> Option<Timestamp> {
        self.activity_times.get(provider_id).copied()
    }

    #[doc = r" Returns the optional managed-account provider key for `provider_id`, when present."]
    #[must_use]
    pub fn managed_account(&self, provider_id: &str) -> Option<&str> {
        self.managed_accounts.get(provider_id).map(String::as_str)
    }

    #[doc = r" Returns the optional trade settlement network for `provider_id`, when present."]
    #[must_use]
    pub fn trade_network(&self, provider_id: &str) -> Option<&str> {
        self.trade_networks.get(provider_id).map(String::as_str)
    }
}

#[doc = r" What the host needs to turn plugin output into book facts; none of it reaches the plugin."]
pub(crate) struct Validation<'a> {
    pub(crate) plugin: &'a PluginId,
    pub(crate) connection: ConnectionId,
    pub(crate) mapping_version: u32,
    pub(crate) assets: &'a dyn Fn(&str) -> Option<CatalogueAsset>,
    #[doc = r" The credential, session state and license the call was given, redacted from every rejection."]
    pub(crate) secrets: &'a [&'a [u8]],
}

fn validate_rotated_credential(bytes: &[u8]) -> Result<Credential, String> {
    let trimmed = bytes.trim_ascii();
    let valid = trimmed
        .iter()
        .all(|byte| byte.is_ascii_graphic() || matches!(byte, b' ' | b'\t' | b'\n' | b'\r'));
    if trimmed.is_empty() || trimmed.len() > MAX_ROTATED_CREDENTIAL_BYTES || !valid {
        return Err(format!(
            "updated-credential must be 1 to {MAX_ROTATED_CREDENTIAL_BYTES} bytes of printable ASCII"
        ));
    }
    Ok(Credential::new(trimmed.to_vec()))
}

impl Validation<'_> {
    fn invalid(&self, provider: Option<&str>, reason: &str) -> PluginError {
        PluginError::InvalidOutput {
            plugin: self.plugin.clone(),
            provider: provider.map(|provider| plugin_text(provider, self.secrets)),
            reason: redacted(reason, self.secrets),
        }
    }

    pub(crate) fn page(&self, output: wit::PageOutput) -> Result<Page, PluginError> {
        if let Some(session) = output.session_state.as_ref()
            && session.len() > MAX_SESSION_STATE_BYTES
        {
            return Err(self.invalid(
                None,
                &format!("session-state exceeds {MAX_SESSION_STATE_BYTES} bytes"),
            ));
        }
        let updated_credential = output
            .updated_credential
            .as_deref()
            .map(validate_rotated_credential)
            .transpose()
            .map_err(|reason| self.invalid(None, &reason))?;
        if output.items.len() > MAX_PLUGIN_CHECKPOINT_RECORDS {
            return Err(self.invalid(
                None,
                &format!("items exceed {MAX_PLUGIN_CHECKPOINT_RECORDS} records"),
            ));
        }
        let items = self.collect_items(output.items)?;
        let accounts = output
            .accounts
            .into_iter()
            .map(|account| ManagedAccount {
                provider_key: account.provider_key,
                kind: account_kind(account.kind),
                label: account.label,
            })
            .collect();
        let checkpoint = PluginCheckpoint {
            connection_id: self.connection,
            accounts,
            records: items.records,
            cursor: output.cursor,
        };
        checkpoint
            .validate()
            .map_err(|error| self.invalid(None, &error.to_string()))?;
        Ok(Page {
            checkpoint,
            deleted: items.deleted,
            activity_times: items.activity_times,
            trade_networks: items.trade_networks,
            managed_accounts: items.managed_accounts,
            done: output.done,
            full_resync_required: output.full_resync_required,
            session_state: output.session_state,
            updated_credential,
        })
    }

    fn collect_items(&self, items: Vec<wit::Item>) -> Result<ValidatedItems, PluginError> {
        let mut seen_ids = BTreeSet::new();
        let mut out = ValidatedItems::with_capacity(items.len());
        for item in items {
            self.validate_item_bounds(&item, &mut seen_ids)?;
            let outcome = self.outcome(&item.provider_id, item.outcome)?;
            out.push(item.provider_id, item.record, self.mapping_version, outcome);
        }
        Ok(out)
    }

    fn validate_item_bounds(
        &self,
        item: &wit::Item,
        seen_ids: &mut BTreeSet<String>,
    ) -> Result<(), PluginError> {
        if item.provider_id.is_empty()
            || item.provider_id.len() > MAX_SOURCE_ID_BYTES
            || !item.provider_id.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(self.invalid(
                Some(&item.provider_id),
                "provider-id must be 1 to 256 printable ASCII bytes without spaces",
            ));
        }
        if item.record.len() > MAX_PLUGIN_RECORD_BYTES {
            return Err(self.invalid(
                Some(&item.provider_id),
                &format!("record exceeds {MAX_PLUGIN_RECORD_BYTES} bytes"),
            ));
        }
        if !seen_ids.insert(item.provider_id.clone()) {
            return Err(self.invalid(Some(&item.provider_id), "duplicate provider-id in page"));
        }
        Ok(())
    }

    pub(crate) fn outcome(
        &self,
        provider_id: &str,
        outcome: wit::Outcome,
    ) -> Result<Outcome, PluginError> {
        match outcome {
            wit::Outcome::Activity(activity) => {
                self.activity(provider_id, activity)
                    .map(|(activity, occurred_at)| Outcome::Activity {
                        activity,
                        occurred_at,
                    })
            }
            wit::Outcome::Trade(trade) => self.trade(provider_id, trade),
            wit::Outcome::Transfer(transfer) => self.transfer(provider_id, transfer),
            wit::Outcome::ArchiveOnly => Ok(Outcome::ArchiveOnly),
            wit::Outcome::Delete => Ok(Outcome::Delete),
        }
        .map_err(|reason| self.invalid(Some(provider_id), &reason))
    }

    pub(super) fn optional_identifier(
        &self,
        value: Option<String>,
        field: &str,
        max_bytes: usize,
    ) -> Result<Option<String>, String> {
        let Some(value) = value else {
            return Ok(None);
        };
        if value.is_empty()
            || value.len() > max_bytes
            || !value.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(format!(
                "{field} {} must be 1 to {max_bytes} printable ASCII bytes without spaces",
                plugin_text(&value, self.secrets)
            ));
        }
        Ok(Some(value))
    }

    fn asset(&self, code: &str) -> Result<CatalogueAsset, String> {
        (self.assets)(code).ok_or_else(|| {
            format!(
                "asset {} is not in the book's catalogue; add it with `clams asset add` and sync again",
                plugin_text(code, self.secrets)
            )
        })
    }
}

struct ValidatedItems {
    records: Vec<PluginRecord>,
    deleted: Vec<String>,
    activity_times: BTreeMap<String, Timestamp>,
    trade_networks: BTreeMap<String, String>,
    managed_accounts: BTreeMap<String, String>,
}

impl ValidatedItems {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            records: Vec::with_capacity(capacity),
            deleted: Vec::new(),
            activity_times: BTreeMap::new(),
            trade_networks: BTreeMap::new(),
            managed_accounts: BTreeMap::new(),
        }
    }

    fn push(
        &mut self,
        provider_id: String,
        record: Vec<u8>,
        mapping_version: u32,
        outcome: Outcome,
    ) {
        let converted = match outcome {
            Outcome::Delete => {
                self.deleted.push(provider_id);
                return;
            }
            Outcome::ArchiveOnly => PluginOutcome::ArchiveOnly,
            Outcome::Activity {
                activity,
                occurred_at,
            } => {
                self.activity_times.insert(provider_id.clone(), occurred_at);
                PluginOutcome::Activity(activity)
            }
            Outcome::Trade {
                trade,
                network,
                managed_account,
            } => {
                if let Some(network) = network {
                    self.trade_networks.insert(provider_id.clone(), network);
                }
                if let Some(account) = managed_account {
                    self.managed_accounts.insert(provider_id.clone(), account);
                }
                PluginOutcome::Trade(trade)
            }
            Outcome::Transfer {
                transfer,
                managed_account,
            } => {
                if let Some(account) = managed_account {
                    self.managed_accounts.insert(provider_id.clone(), account);
                }
                PluginOutcome::Transfer(transfer)
            }
        };
        self.records.push(PluginRecord {
            provider_id,
            record,
            mapping_version,
            outcome: converted,
        });
    }
}
