#![doc = "Realized gains row and its status: why a row is or is not a complete gain or loss."]

use chrono::{DateTime, Utc};
use clams_ledger::{Amount, JournalId};
use clams_lots::{Basis, SelectionPolicy};
use clams_reports::realized_gains::{DisposalLeg, GainRow, ProceedsValue, SignedGain};
use clams_source::EventId;
use clams_storage_sqlite::api::journal::JournalConnectionMetadata;

use super::types::{DisposalRate, RealizedGainsReceipt, ValuedDisposal};

#[doc = r" Why a row is, or is not, a complete gain or loss."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowStatus {
    #[doc = r" Principal or fee row with known basis and proceeds; the gain is exact."]
    Complete,
    #[doc = r" The selected basis is unknown."]
    UnknownBasis,
    #[doc = "An unmatched transfer has no known proceeds, regardless of cached prices."]
    UnknownProceeds,
    #[doc = r" No rate is stored for the disposal hour, so proceeds are unknown."]
    MissingRate,
    #[doc = r" The nearest stored rate is older than its window, so proceeds are unknown."]
    StaleRate,
    #[doc = r" Unknown basis and no stored rate."]
    MissingRateUnknownBasis,
    #[doc = r" Unknown basis and a stale rate."]
    StaleRateUnknownBasis,
}

impl RowStatus {
    #[doc = r" Stable lowercase name used in exports."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::UnknownBasis => "unknown_basis",
            Self::UnknownProceeds => "unknown_proceeds",
            Self::MissingRate => "missing_rate",
            Self::StaleRate => "stale_rate",
            Self::MissingRateUnknownBasis => "missing_rate_unknown_basis",
            Self::StaleRateUnknownBasis => "stale_rate_unknown_basis",
        }
    }

    pub(super) const fn classify(rate: &DisposalRate, basis_unknown: bool) -> Self {
        match (rate, basis_unknown) {
            (DisposalRate::Applied { .. } | DisposalRate::Journal, false) => Self::Complete,
            (DisposalRate::Applied { .. } | DisposalRate::Journal, true) => Self::UnknownBasis,
            (DisposalRate::Missing { .. }, false) => Self::MissingRate,
            (DisposalRate::Stale { .. }, false) => Self::StaleRate,
            (DisposalRate::Missing { .. }, true) => Self::MissingRateUnknownBasis,
            (DisposalRate::Stale { .. }, true) => Self::StaleRateUnknownBasis,
        }
    }
}

#[doc = "Immutable source metadata shared by all selected rows of a producing journal."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealizedGainsSource(std::sync::Arc<SourceRecord>);

#[derive(Debug, PartialEq, Eq)]
struct SourceRecord {
    journal_id: JournalId,
    event_id: EventId,
    note: Option<String>,
    connections: Vec<JournalConnectionMetadata>,
}

impl RealizedGainsSource {
    pub(super) fn new(
        journal_id: JournalId,
        event_id: EventId,
        note: Option<String>,
        connections: Vec<JournalConnectionMetadata>,
    ) -> Self {
        Self(std::sync::Arc::new(SourceRecord {
            journal_id,
            event_id,
            note,
            connections,
        }))
    }

    #[doc = "Producing journal identity, distinct from both the lot and source event."]
    #[must_use]
    pub fn journal_id(&self) -> &JournalId {
        &self.0.journal_id
    }

    #[doc = "Retained source event accepted by note and tag edits."]
    #[must_use]
    pub fn event_id(&self) -> &EventId {
        &self.0.event_id
    }

    #[doc = "Current source note in this immutable report snapshot."]
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.0.note.as_deref()
    }

    #[doc = "Distinct owned Bitcoin posting connections on the relevant debit or credit side."]
    #[must_use]
    pub fn connections(&self) -> &[JournalConnectionMetadata] {
        &self.0.connections
    }
}

#[doc = r" One selected acquisition within a disposal, flattened for display and export."]
#[derive(Clone, Debug)]
pub struct RealizedGainsRow {
    #[doc = r" Generated economic disposal identity, distinct from its retained source event."]
    pub disposal_lot_id: String,
    #[doc = "Retained disposal source and current annotations."]
    pub disposal_source: RealizedGainsSource,
    #[doc = r" Economic recognition time of the disposal."]
    pub disposal_at: DateTime<Utc>,
    #[doc = r" Evidence reference of the disposal."]
    pub disposal_evidence: String,
    #[doc = r" Principal or fee leg."]
    pub leg: DisposalLeg,
    #[doc = r" Generated economic acquisition identity, distinct from its retained source event."]
    pub acquisition_lot_id: String,
    #[doc = "Observed acquisition source, absent when earlier funding is unknown."]
    pub acquisition_source: Option<RealizedGainsSource>,
    #[doc = r" Economic recognition time of the acquisition."]
    pub acquisition_at: DateTime<Utc>,
    #[doc = r" Evidence reference of the acquisition."]
    pub acquisition_evidence: String,
    #[doc = r" Satoshis taken from the acquisition, at precision three."]
    pub quantity: Amount,
    #[doc = r" Selected cost in the pool's basis units, or the unknown-basis evidence."]
    pub cost_basis: Basis,
    #[doc = r" Allocated proceeds in the pool's basis units, net of any attached fee and so possibly"]
    #[doc = r" negative, or the missing-rate evidence."]
    pub proceeds: ProceedsValue,
    #[doc = r" Exact gain or loss; present only when basis and proceeds are known."]
    pub gain: Option<SignedGain>,
    #[doc = r" Why the row is or is not complete."]
    pub status: RowStatus,
    #[doc = r" Rate evidence behind the proceeds."]
    pub rate: DisposalRate,
    #[doc = r" Lot selection method recorded with the inventory."]
    pub policy: SelectionPolicy,
}

impl ValuedDisposal {
    pub(super) fn row(
        &self,
        row: &GainRow,
        policy: SelectionPolicy,
        disposal_source: RealizedGainsSource,
        acquisition_source: Option<RealizedGainsSource>,
    ) -> RealizedGainsRow {
        let outcome = self.gains.outcome();
        let selection = row.selection();
        let acquisition = &selection.acquisition;
        RealizedGainsRow {
            disposal_source,
            disposal_lot_id: outcome.disposal.key().id().as_str().to_owned(),
            disposal_at: outcome.disposal.recognized_at(),
            disposal_evidence: outcome.disposal.evidence().as_str().to_owned(),
            leg: self.gains.leg(),
            acquisition_source,
            acquisition_lot_id: acquisition.key().id().as_str().to_owned(),
            acquisition_at: acquisition.recognized_at(),
            acquisition_evidence: acquisition.evidence().as_str().to_owned(),
            quantity: selection.quantity,
            cost_basis: selection.basis.clone(),
            proceeds: row.proceeds().clone(),
            gain: row.gain(),
            status: if matches!(self.rate, DisposalRate::Journal)
                && matches!(row.proceeds(), ProceedsValue::Unknown { .. })
            {
                RowStatus::UnknownProceeds
            } else {
                RowStatus::classify(&self.rate, matches!(selection.basis, Basis::Unknown { .. }))
            },
            rate: self.rate.clone(),
            policy,
        }
    }
}

impl RealizedGainsReceipt {
    #[doc = r" Every selected acquisition of every disposal leg as a flat row, in causal order."]
    #[must_use]
    pub fn rows(&self) -> &[RealizedGainsRow] {
        &self.rows
    }
}
