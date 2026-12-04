#![doc = "Realized gains row and its status: why a row is or is not a complete gain or loss."]

use clams_ledger::{Amount, AmountError, JournalId, Timestamp};
use clams_lots::{
    Basis, CostMethod, DisposalTreatment, MatchedBy, PortfolioTerms, RowTerms, Settlement,
};
use clams_reports::realized_gains::{
    DisposalLeg, GainRow, ProceedsValue, SignedAmount, SignedGain,
};
use clams_source::EventId;
use clams_storage_sqlite::api::journal::JournalConnectionMetadata;

use super::types::{DisposalRate, RealizedGainsReceipt, ValuedDisposal};

#[doc = r" Why a row is, or is not, a complete gain or loss."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowStatus {
    #[doc = r" Principal or fee row with known basis and proceeds; the gain is exact."]
    Complete,
    #[doc = r" The selected basis is unknown."]
    UnknownBasis,
    #[doc = "Proceeds are unknown (for example an unmatched transfer or unvalued attached fee) despite a journal or applied principal rate."]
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

    pub(super) const fn classify(
        rate: &DisposalRate,
        basis_unknown: bool,
        proceeds_unknown: bool,
    ) -> Self {
        match (rate, basis_unknown, proceeds_unknown) {
            (DisposalRate::Applied { .. } | DisposalRate::Journal, _, true) => {
                Self::UnknownProceeds
            }
            (DisposalRate::Applied { .. } | DisposalRate::Journal, false, false) => Self::Complete,
            (DisposalRate::Applied { .. } | DisposalRate::Journal, true, false) => {
                Self::UnknownBasis
            }
            (DisposalRate::Missing { .. }, false, _) => Self::MissingRate,
            (DisposalRate::Stale { .. }, false, _) => Self::StaleRate,
            (DisposalRate::Missing { .. }, true, _) => Self::MissingRateUnknownBasis,
            (DisposalRate::Stale { .. }, true, _) => Self::StaleRateUnknownBasis,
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
    kind: String,
    note: Option<String>,
    tags: Vec<String>,
    connections: Vec<JournalConnectionMetadata>,
}

impl RealizedGainsSource {
    pub(crate) fn new(
        journal_id: JournalId,
        event_id: EventId,
        kind: String,
        note: Option<String>,
        tags: Vec<String>,
        connections: Vec<JournalConnectionMetadata>,
    ) -> Self {
        Self(std::sync::Arc::new(SourceRecord {
            journal_id,
            event_id,
            kind,
            note,
            tags,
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

    #[doc = "Source journal activity kind (for example `trade`, `payment`, or `fee`)."]
    #[must_use]
    pub fn activity_kind(&self) -> &str {
        &self.0.kind
    }

    #[doc = "Current source note in this immutable report snapshot."]
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.0.note.as_deref()
    }

    #[doc = "Current source tags in this immutable report snapshot."]
    #[must_use]
    pub fn tags(&self) -> &[String] {
        &self.0.tags
    }

    #[doc = "Distinct owned Bitcoin posting connections on the relevant debit or credit side."]
    #[must_use]
    pub fn connections(&self) -> &[JournalConnectionMetadata] {
        &self.0.connections
    }
}

#[doc = r" The acquisition lot one row disposes of."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct RealizedGainsAcquisition {
    #[doc = r" Generated economic acquisition identity, distinct from its retained source event."]
    pub lot_id: String,
    #[doc = "Observed acquisition source, absent when earlier funding is unknown."]
    pub source: Option<RealizedGainsSource>,
    #[doc = r" Economic recognition time of the acquisition."]
    pub at: Timestamp,
    #[doc = r" Effective holding-period start time when different from `at` (wash-sale tacking or"]
    #[doc = r" carryover basis)."]
    pub holding_period_start: Option<Timestamp>,
    #[doc = r" Evidence reference of the acquisition."]
    pub evidence: String,
}

#[doc = r" One selected acquisition or pooled position within a disposal, flattened for display and export."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct RealizedGainsRow {
    #[doc = r" Generated economic disposal identity, distinct from its retained source event."]
    pub disposal_lot_id: String,
    #[doc = "Retained disposal source and current annotations."]
    pub disposal_source: RealizedGainsSource,
    #[doc = r" Economic recognition time of the disposal."]
    pub disposal_at: Timestamp,
    #[doc = r" Evidence reference of the disposal."]
    pub disposal_evidence: String,
    #[doc = r" Principal or fee leg."]
    pub leg: DisposalLeg,
    #[doc = r" The acquisition lot the row disposes of, absent for a pooled row of an average method,"]
    #[doc = r" which has no acquisition and no holding period."]
    pub acquisition: Option<RealizedGainsAcquisition>,
    #[doc = r" Satoshis taken from the acquisition, at precision three."]
    pub quantity: Amount,
    #[doc = r" Selected cost in the pool's basis units, or the unknown-basis evidence."]
    pub cost_basis: Basis,
    #[doc = r" Allocated proceeds in the pool's basis units, net of any attached fee and so possibly"]
    #[doc = r" negative, or the missing-rate evidence."]
    pub proceeds: ProceedsValue,
    #[doc = r" Gross proceeds allocated to this row before deducting selling expenses."]
    pub gross_proceeds: ProceedsValue,
    #[doc = r" Selling expense (fiat fee plus attached BTC fee) allocated to this row."]
    pub selling_expense: Option<Amount>,
    #[doc = r" Exact gain or loss; present only when basis and proceeds are known."]
    pub gain: Option<SignedGain>,
    #[doc = r" Why the row is or is not complete."]
    pub status: RowStatus,
    #[doc = r" Rate evidence behind the proceeds."]
    pub rate: DisposalRate,
    #[doc = r" Cost method of the gains policy in force at the disposal."]
    pub method: CostMethod,
    #[doc = r" Final, or provisional while a policy window or period is open at the end of the data."]
    pub settlement: Settlement,
    #[doc = r" What matched this row's units to the disposal; `pool` for a pooled row."]
    pub matched_by: MatchedBy,
    #[doc = r" Disallowed loss of an earlier disposal carried in this row's cost basis."]
    pub basis_adjustment: Option<Amount>,
    #[doc = r" The part of this row's loss disallowed because its units were replaced."]
    pub disallowed_loss: Option<Amount>,
    #[doc = r" When the user recorded the designation that matched this row; absent unless"]
    #[doc = r" `matched_by` is a designation."]
    pub designated_at: Option<Timestamp>,
    #[doc = r" Tax realization treatment applied to this disposal leg."]
    pub treatment: DisposalTreatment,
    #[doc = r" Whether this row drew from a pre-cutover grandfathered pool."]
    pub grandfathered: bool,
    #[doc = r" Form 2086 portfolio-proportional cession terms, when applicable."]
    pub portfolio: Option<PortfolioTerms>,
}

impl ValuedDisposal {
    pub(super) fn row(
        &self,
        (index, row): (usize, &GainRow),
        method: CostMethod,
        disposal_source: RealizedGainsSource,
        acquisition_source: Option<RealizedGainsSource>,
        designated_at: Option<Timestamp>,
        selling_expense: Option<Amount>,
    ) -> Result<RealizedGainsRow, AmountError> {
        let disposal = self.gains.disposal();
        let selection = row.selection();
        let terms = self.terms.get(index).cloned().unwrap_or(RowTerms {
            matched_by: MatchedBy::Method,
            basis_adjustment: None,
            disallowed_loss: None,
            grandfathered: false,
            portfolio: None,
        });
        let gross_proceeds = add_expense_to_proceeds(row.proceeds(), selling_expense)?;
        Ok(RealizedGainsRow {
            disposal_source,
            disposal_lot_id: disposal.key().id().as_str().to_owned(),
            disposal_at: disposal.recognized_at(),
            disposal_evidence: disposal.evidence().as_str().to_owned(),
            leg: self.gains.leg(),
            acquisition: selection.source.acquisition().map(|acquisition| {
                let start = acquisition.holding_period_start();
                RealizedGainsAcquisition {
                    lot_id: acquisition.key().id().as_str().to_owned(),
                    source: acquisition_source,
                    at: acquisition.recognized_at(),
                    holding_period_start: (start != acquisition.recognized_at()).then_some(start),
                    evidence: acquisition.evidence().as_str().to_owned(),
                }
            }),
            quantity: selection.quantity,
            cost_basis: selection.basis.clone(),
            proceeds: row.proceeds().clone(),
            gross_proceeds,
            selling_expense,
            gain: row.gain(),
            status: RowStatus::classify(
                &self.rate,
                matches!(selection.basis, Basis::Unknown { .. }),
                matches!(row.proceeds(), ProceedsValue::Unknown { .. }),
            ),
            rate: self.rate.clone(),
            method,
            settlement: self.settlement,
            matched_by: terms.matched_by,
            basis_adjustment: terms.basis_adjustment,
            disallowed_loss: terms.disallowed_loss,
            designated_at: designated_at.filter(|_| terms.matched_by == MatchedBy::Designation),
            treatment: self.treatment,
            grandfathered: terms.grandfathered,
            portfolio: terms.portfolio,
        })
    }
}

fn add_expense_to_proceeds(
    proceeds: &ProceedsValue,
    expense: Option<Amount>,
) -> Result<ProceedsValue, AmountError> {
    let Some(expense) = expense else {
        return Ok(proceeds.clone());
    };
    let ProceedsValue::Known(net) = proceeds else {
        return Ok(proceeds.clone());
    };
    let gross = match *net {
        SignedAmount::NonNegative(amount) => {
            SignedAmount::NonNegative(amount.checked_add(expense)?)
        }
        SignedAmount::Negative(amount) => {
            if expense.value() >= amount.value() {
                SignedAmount::NonNegative(expense.checked_sub(amount)?)
            } else {
                SignedAmount::Negative(amount.checked_sub(expense)?)
            }
        }
    };
    Ok(ProceedsValue::Known(gross))
}

impl RealizedGainsReceipt {
    #[doc = r" Every row of every disposal leg, in causal order."]
    #[must_use]
    pub fn rows(&self) -> &[RealizedGainsRow] {
        &self.rows
    }
}
