#![doc = "Cached display labels and owned-asset membership for one page of journals."]

use std::collections::{BTreeMap, BTreeSet};

use clams_engine::{EngineRead, api::journal::JournalEvent};
use clams_ledger::{AccountId, AssetId, ConnectionId};

use crate::{connection::selector::label, storage::CliResult};

#[doc = "Cached display labels for one page of journals so rendering avoids repeated SQLite reads."]
pub(crate) struct LabelCache {
    owned_assets: BTreeSet<AccountId>,
    accounts: BTreeMap<AccountId, AccountInfo>,
    assets: BTreeMap<AssetId, AssetLabel>,
    connections: BTreeMap<ConnectionId, String>,
}

#[derive(Clone)]
pub(super) struct AccountInfo {
    pub(super) label: String,
    pub(super) key: Option<String>,
    pub(super) kind: Option<&'static str>,
}

#[derive(Clone)]
pub(super) struct AssetLabel {
    pub(super) code: Option<String>,
    pub(super) unit: Option<String>,
    pub(super) text: String,
}

impl LabelCache {
    #[doc = "Creates a cache seeded with owned asset account IDs from the book's chart."]
    pub(crate) fn new(read: &EngineRead<'_>) -> CliResult<Self> {
        let owned_assets = crate::chart::persisted_chart(read)?.owned_asset_accounts();
        Ok(Self {
            owned_assets,
            accounts: BTreeMap::new(),
            assets: BTreeMap::new(),
            connections: BTreeMap::new(),
        })
    }

    pub(super) fn is_owned_asset(&self, id: AccountId) -> bool {
        self.owned_assets.contains(&id)
    }

    pub(super) fn account(
        &mut self,
        read: &EngineRead<'_>,
        id: AccountId,
    ) -> CliResult<AccountInfo> {
        if let Some(cached) = self.accounts.get(&id) {
            return Ok(cached.clone());
        }
        let resolved = read.account(id)?.map_or_else(
            || AccountInfo {
                label: id.to_string(),
                key: None,
                kind: None,
            },
            |record| AccountInfo {
                label: record.definition.label,
                key: Some(record.definition.key),
                kind: Some(account_kind_str(record.definition.kind)),
            },
        );
        self.accounts.insert(id, resolved.clone());
        Ok(resolved)
    }

    pub(super) fn asset(&mut self, read: &EngineRead<'_>, id: AssetId) -> CliResult<AssetLabel> {
        if let Some(cached) = self.assets.get(&id) {
            return Ok(cached.clone());
        }
        let resolved = read.asset(id)?.map_or_else(
            || AssetLabel {
                code: None,
                unit: None,
                text: id.to_string(),
            },
            |record| {
                let text = crate::display::asset_unit(
                    &record.definition.code,
                    record.definition.unit.as_str(),
                );
                AssetLabel {
                    code: Some(record.definition.code),
                    unit: Some(record.definition.unit.as_str().to_owned()),
                    text,
                }
            },
        );
        self.assets.insert(id, resolved.clone());
        Ok(resolved)
    }

    pub(crate) fn connection(
        &mut self,
        read: &EngineRead<'_>,
        id: ConnectionId,
    ) -> CliResult<String> {
        if let Some(cached) = self.connections.get(&id) {
            return Ok(cached.clone());
        }
        let resolved = label(read, id)?;
        self.connections.insert(id, resolved.clone());
        Ok(resolved)
    }
}

const fn account_kind_str(kind: clams_engine::api::catalogue::AccountKind) -> &'static str {
    match kind {
        clams_engine::api::catalogue::AccountKind::Asset => "asset",
        clams_engine::api::catalogue::AccountKind::Liability => "liability",
        clams_engine::api::catalogue::AccountKind::Equity => "equity",
        clams_engine::api::catalogue::AccountKind::Income => "income",
        clams_engine::api::catalogue::AccountKind::Expense => "expense",
        _ => "unknown",
    }
}

#[doc = "Combines user note, tags, and source-derived memo/label/address into one human table cell."]
pub(super) fn summary_note_cell(event: &JournalEvent) -> String {
    let mut parts = Vec::new();
    if let Some(note) = event.metadata.note.as_deref()
        && !note.is_empty()
    {
        parts.push(note.to_owned());
    } else if let Some(memo) = event.details.memo.as_deref()
        && !memo.is_empty()
        && !is_raw_lightning_invoice(memo)
    {
        parts.push(memo.to_owned());
    } else if let Some(label) = event.details.label.as_deref()
        && !label.is_empty()
    {
        parts.push(label.to_owned());
    } else if let Some(addr) = event.details.counterparty_address.as_deref()
        && !addr.is_empty()
    {
        parts.push(format!("to {addr}"));
    }
    if !event.metadata.tags.is_empty() {
        parts.push(format!("[{}]", event.metadata.tags.join(", ")));
    }
    parts.join(" ")
}

fn is_raw_lightning_invoice(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.contains(char::is_whitespace) || trimmed.len() < 32 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("lnbc")
        || lower.starts_with("lntb")
        || lower.starts_with("lnbcrt")
        || lower.starts_with("lno1")
}

#[doc = "Builds the key/value header fields for `journals get` including source-derived details."]
pub(super) fn detail_fields(
    read: &EngineRead<'_>,
    event: &JournalEvent,
) -> CliResult<Vec<Vec<String>>> {
    let mut fields = vec![
        vec!["Journal".to_owned(), event.journal.id().to_string()],
        vec![
            "Time".to_owned(),
            crate::display::utc(event.journal.timestamp()),
        ],
        vec!["Kind".to_owned(), event.kind.clone()],
        vec!["Event".to_owned(), event.metadata.event_id.to_string()],
        vec!["Excluded".to_owned(), event.metadata.excluded.to_string()],
    ];
    if let Some(memo) = event.details.memo.as_deref() {
        fields.push(vec!["Memo".to_owned(), memo.to_owned()]);
    }
    if let Some(label) = event.details.label.as_deref() {
        fields.push(vec!["Label".to_owned(), label.to_owned()]);
    }
    if let Some(hash) = event.details.payment_hash.as_deref() {
        fields.push(vec!["Payment hash".to_owned(), hash.to_owned()]);
    }
    if let Some(addr) = event.details.counterparty_address.as_deref() {
        fields.push(vec!["Counterparty address".to_owned(), addr.to_owned()]);
    }
    fields.extend([
        vec![
            "Note".to_owned(),
            event
                .metadata
                .note
                .clone()
                .unwrap_or_else(|| "none".to_owned()),
        ],
        vec![
            "Tags".to_owned(),
            if event.metadata.tags.is_empty() {
                "none".to_owned()
            } else {
                event.metadata.tags.join(", ")
            },
        ],
        vec![
            "Rate override".to_owned(),
            event.metadata.btc_fiat_override.as_ref().map_or_else(
                || "none".to_owned(),
                |value| format!("{} {}", value.pair, value.rate),
            ),
        ],
        vec![
            "Tax treatment".to_owned(),
            crate::metadata::tax_treatment_text(event.metadata.tax_treatment.as_ref()),
        ],
        vec![
            "Custody".to_owned(),
            crate::metadata::custody_text(read, event.metadata.custody.as_ref())?,
        ],
    ]);
    Ok(fields)
}
