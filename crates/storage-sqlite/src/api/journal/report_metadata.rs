#![doc = r" Complete catalogue display metadata required by one immutable journal generation."]

use clams_ledger::{AccountId, AssetId, ConnectionId};

use crate::api::RecordLifecycle;
use crate::api::catalogue::{AccountDefinition, AccountKind};

#[doc = r" Last durable account display facts for a generation-referenced account."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalAccountMetadata {
    #[doc = r" Ledger account identity."]
    pub id: AccountId,
    #[doc = r" Last application display label."]
    pub label: String,
    #[doc = r" Last account classification."]
    pub kind: AccountKind,
}

#[doc = r" Last durable asset display facts for a generation-referenced asset."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalAssetMetadata {
    #[doc = r" Ledger asset identity."]
    pub id: AssetId,
    #[doc = r" Canonical report code."]
    pub code: String,
    #[doc = r" Canonical native quantity unit or the asset's canonical code."]
    pub unit: String,
    #[doc = r" Native decimal precision."]
    pub precision: u8,
}

#[doc = r" Last durable connection display facts for a generation-referenced connection."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalConnectionMetadata {
    #[doc = r" Source network, or absent when no network authority was retained."]
    pub network: Option<String>,
    #[doc = r" Posting connection identity."]
    pub id: ConnectionId,
    #[doc = r" Last application display label."]
    pub label: String,
    #[doc = r" Lifecycle status of the connection configuration."]
    pub lifecycle: RecordLifecycle,
}

#[doc = r" Complete, deterministically ordered report metadata for one journal generation."]
#[doc = r""]
#[doc = r" `accounts` contains only generation-referenced IDs and effective adjustment"]
#[doc = r" targets. `account_definitions` adds the minimum required parent ancestry so a"]
#[doc = r" report can reconstruct that chart from the same read view, including retained"]
#[doc = r" account tombstones."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalReportMetadata {
    #[doc = r" Account rows ordered by identity."]
    pub accounts: Vec<JournalAccountMetadata>,
    #[doc = r" Referenced account definitions and only the ancestry required to form a chart."]
    pub account_definitions: Vec<AccountDefinition>,
    #[doc = r" Asset rows ordered by identity."]
    pub assets: Vec<JournalAssetMetadata>,
    #[doc = r" Connection rows ordered by identity."]
    pub connections: Vec<JournalConnectionMetadata>,
    #[doc = r" Labels sources reported for their instruments; unlabelled instruments are absent."]
    pub instrument_labels: std::collections::BTreeMap<clams_ledger::Instrument, String>,
}
