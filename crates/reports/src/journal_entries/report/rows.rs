#![doc = r" Journal entry report rows."]

use std::collections::BTreeMap;
use std::sync::Arc;

use super::{JournalAnnotation, ReportError, ReportRange};
use crate::{ReportCoverage, ReportStatus};
use chrono::{DateTime, Utc};
use clams_ledger::{
    AccountId, Amount, AssetId, ConnectionId, EntrySide, Instrument, JournalId, LineId, PostingId,
    PostingRole,
};

#[doc = r" One owned posting projection suitable for display or transport encoding."]
#[doc = r""]
#[doc = r" Amounts, identities, sides, roles, and per-line connection attribution are"]
#[doc = r" copied directly from the validated ledger posting. Labels and unit text are"]
#[doc = r" snapshots of the supplied report metadata."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntryRow {
    pub(super) journal_id: JournalId,
    pub(super) line_id: LineId,
    pub(super) posting_id: PostingId,
    pub(super) timestamp: DateTime<Utc>,
    pub(super) account_id: AccountId,
    pub(super) account_label: String,
    pub(super) instrument: Instrument,
    pub(super) instrument_label: Option<String>,
    pub(super) connection_label: String,
    pub(super) network: Option<String>,
    pub(super) connection_deleted: bool,
    pub(super) asset_id: AssetId,
    pub(super) asset_code: String,
    pub(super) unit: String,
    pub(super) side: EntrySide,
    pub(super) amount: Amount,
    pub(super) role: PostingRole,
    pub(super) annotation: Arc<JournalAnnotation>,
}

impl JournalEntryRow {
    #[doc = "Returns the source event ID supplied by the metadata owner, when available."]
    #[must_use]
    pub fn event_id(&self) -> Option<&str> {
        self.annotation.event_id()
    }

    #[doc = r" Returns the journal containing this posting."]
    #[must_use]
    pub const fn journal_id(&self) -> &JournalId {
        &self.journal_id
    }

    #[doc = r" Returns the posting line identifier within the journal."]
    #[must_use]
    pub const fn line_id(&self) -> &LineId {
        &self.line_id
    }

    #[doc = r" Returns the deterministic identity derived from journal and line IDs."]
    #[must_use]
    pub const fn posting_id(&self) -> &PostingId {
        &self.posting_id
    }

    #[doc = r" Returns the journal timestamp without reducing its precision."]
    #[must_use]
    pub const fn timestamp(&self) -> DateTime<Utc> {
        self.timestamp
    }

    #[doc = r" Returns the posting account identifier."]
    #[must_use]
    pub const fn account_id(&self) -> AccountId {
        self.account_id
    }

    #[doc = r" Returns the account label captured for this report."]
    #[must_use]
    pub fn account_label(&self) -> &str {
        &self.account_label
    }

    #[doc = r" Returns the posting's wallet or provider connection identifier."]
    #[must_use]
    pub const fn connection_id(&self) -> ConnectionId {
        self.instrument.connection_id()
    }

    #[doc = r" Returns the connection label captured for this report."]
    #[must_use]
    pub fn connection_label(&self) -> &str {
        &self.connection_label
    }

    #[doc = r" Returns the instrument the posting moves."]
    #[must_use]
    pub const fn instrument(&self) -> Instrument {
        self.instrument
    }

    #[doc = r" Returns the instrument's kind label, such as `channel` or `node_wallet`."]
    #[must_use]
    pub const fn instrument_kind(&self) -> &'static str {
        self.instrument.kind().as_str()
    }

    #[doc = r" Returns the provider's identifier of the instrument; empty for singleton kinds."]
    #[must_use]
    pub fn instrument_id(&self) -> String {
        self.instrument.reference()
    }

    #[doc = r" Returns the source's label for the instrument, when it reported one."]
    #[must_use]
    pub fn instrument_label(&self) -> Option<&str> {
        self.instrument_label.as_deref()
    }

    #[doc = r" Returns this posting's retained source network, absent when unscoped."]
    #[must_use]
    pub fn network(&self) -> Option<&str> {
        self.network.as_deref()
    }

    #[doc = r" Returns whether the connection had been deleted when metadata was assembled."]
    #[must_use]
    pub const fn connection_deleted(&self) -> bool {
        self.connection_deleted
    }

    #[doc = r" Returns the posting asset identifier."]
    #[must_use]
    pub const fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    #[doc = r" Returns the asset code captured for this report."]
    #[must_use]
    pub fn asset_code(&self) -> &str {
        &self.asset_code
    }

    #[doc = r" Returns the explicit asset unit captured for this report."]
    #[must_use]
    pub fn unit(&self) -> &str {
        &self.unit
    }

    #[doc = r" Returns the posting's accounting side."]
    #[must_use]
    pub const fn side(&self) -> EntrySide {
        self.side
    }

    #[doc = r" Returns the exact posting magnitude with its declared precision."]
    #[must_use]
    pub const fn amount(&self) -> Amount {
        self.amount
    }

    #[doc = r" Returns the posting's fee-recognition role."]
    #[must_use]
    pub const fn role(&self) -> PostingRole {
        self.role
    }

    #[doc = r" Returns the user tags attached to this posting's journal."]
    #[must_use]
    pub fn tags(&self) -> &[String] {
        self.annotation.tags()
    }

    #[doc = r" Returns the user note attached to this posting's journal."]
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.annotation.note()
    }

    #[doc = r" Returns the tags joined for the CSV `tags` cell."]
    #[must_use]
    pub fn tag_list(&self) -> String {
        self.annotation.tag_list()
    }
}

#[doc = r" A deterministic journal-entry report and its explicit input coverage."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntriesReport {
    pub(super) rows: Vec<JournalEntryRow>,
    pub(super) journal_count: usize,
    pub(super) range: ReportRange,
    pub(super) coverage: ReportCoverage,
}

#[doc = r" One fully validated journal's report rows."]
#[doc = r""]
#[doc = r" A batch is never split across storage pages or CSV calls. Rows retain the"]
#[doc = r" ledger's canonical ascending line-ID order."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntryBatch {
    pub(super) journal_id: JournalId,
    pub(super) timestamp: DateTime<Utc>,
    pub(super) rows: Vec<JournalEntryRow>,
}

impl JournalEntryBatch {
    #[doc = r" Returns the journal identity shared by every row in the batch."]
    #[must_use]
    pub const fn journal_id(&self) -> &JournalId {
        &self.journal_id
    }

    #[doc = r" Returns the journal timestamp shared by every row in the batch."]
    #[must_use]
    pub const fn timestamp(&self) -> DateTime<Utc> {
        self.timestamp
    }

    #[doc = r" Returns the validated rows in ascending line-ID order."]
    #[must_use]
    pub fn rows(&self) -> &[JournalEntryRow] {
        &self.rows
    }
}

impl JournalEntriesReport {
    #[doc = r" Returns rows ordered by timestamp, journal ID, and line ID."]
    #[must_use]
    pub fn rows(&self) -> &[JournalEntryRow] {
        &self.rows
    }

    #[doc = r" Returns the number of selected whole journal groups."]
    #[must_use]
    pub const fn journal_count(&self) -> usize {
        self.journal_count
    }

    #[doc = r" Returns the range used to select journal groups."]
    #[must_use]
    pub const fn range(&self) -> ReportRange {
        self.range
    }

    #[doc = r" Returns the caller-supplied description of input coverage."]
    #[must_use]
    pub const fn coverage(&self) -> &ReportCoverage {
        &self.coverage
    }

    #[doc = r" Returns the report status derived from its coverage."]
    #[must_use]
    pub fn status(&self) -> ReportStatus {
        self.coverage.status()
    }

    #[doc = r" Returns checked debit and credit totals for every asset present in `rows`, in first-seen asset order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`ReportError::TotalOverflow`] if any asset total overflows."]
    pub fn asset_totals(&self) -> Result<Vec<JournalAssetTotal>, ReportError> {
        let mut order = Vec::new();
        let mut by_asset = BTreeMap::<AssetId, JournalAssetTotal>::new();
        for row in &self.rows {
            let asset_id = row.asset_id;
            let entry = if let Some(existing) = by_asset.get_mut(&asset_id) {
                existing
            } else {
                let zero = Amount::zero(row.amount.precision())
                    .map_err(|source| ReportError::TotalOverflow { asset_id, source })?;
                order.push(asset_id);
                by_asset
                    .entry(asset_id)
                    .or_insert_with(|| JournalAssetTotal {
                        asset_id,
                        asset_code: row.asset_code.clone(),
                        unit: row.unit.clone(),
                        debit: zero,
                        credit: zero,
                    })
            };
            match row.side {
                EntrySide::Debit => {
                    entry.debit = entry
                        .debit
                        .checked_add(row.amount)
                        .map_err(|source| ReportError::TotalOverflow { asset_id, source })?;
                }
                EntrySide::Credit => {
                    entry.credit = entry
                        .credit
                        .checked_add(row.amount)
                        .map_err(|source| ReportError::TotalOverflow { asset_id, source })?;
                }
            }
        }
        Ok(order
            .into_iter()
            .filter_map(|asset_id| by_asset.remove(&asset_id))
            .collect())
    }
}

#[doc = r" Total debits and credits of one asset across every selected journal posting."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalAssetTotal {
    asset_id: AssetId,
    asset_code: String,
    unit: String,
    debit: Amount,
    credit: Amount,
}

impl JournalAssetTotal {
    #[doc = r" Returns the asset identifier."]
    #[must_use]
    pub const fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    #[doc = r" Returns the asset code."]
    #[must_use]
    pub fn asset_code(&self) -> &str {
        &self.asset_code
    }

    #[doc = r" Returns the explicit asset unit."]
    #[must_use]
    pub fn unit(&self) -> &str {
        &self.unit
    }

    #[doc = r" Returns total debits for this asset across the selected rows."]
    #[must_use]
    pub const fn debit(&self) -> Amount {
        self.debit
    }

    #[doc = r" Returns total credits for this asset across the selected rows."]
    #[must_use]
    pub const fn credit(&self) -> Amount {
        self.credit
    }
}
