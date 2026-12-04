#![doc = r" Disposal legs, proceeds and realized gain rows."]

use clams_ledger::{Amount, AmountError, AssetId, Timestamp};
use thiserror::Error;

use super::{ProceedsValue, SignedAmount};
use crate::{
    Acquisition, Basis, Disposal, EvidenceRef, LotError, LotSelection, LotTotals, PoolScope,
};

#[doc = r" Distinct ordered dispositions sharing one inventory event key."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DisposalLeg {
    #[doc = r" External economic principal."]
    Principal,
    #[doc = r" Bitcoin fee outflow, a disposal of the fee bitcoin in its own right."]
    Fee,
}

#[doc = r" Explicit known or missing proceeds and their declared unit and evidence."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proceeds {
    asset: AssetId,
    precision: u8,
    value: ProceedsValue,
    evidence: EvidenceRef,
}
impl Proceeds {
    #[doc = r" Validates precision without inferring valuation or fee treatment."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for unsupported or inconsistent precision."]
    pub fn try_new(
        asset: AssetId,
        precision: u8,
        value: Basis,
        evidence: EvidenceRef,
    ) -> Result<Self, GainsError> {
        Amount::zero(precision)?;
        if matches!(&value, Basis::Known(amount) if amount.precision() != precision) {
            return Err(GainsError::Scope);
        }
        Ok(Self {
            asset,
            precision,
            value: value.into(),
            evidence,
        })
    }
    #[doc = r" These proceeds net of a known selling `expense`, negative when the expense is larger."]
    #[doc = r" Unknown proceeds stay unknown."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error when `expense` has another precision or the subtraction overflows."]
    pub fn less_expense(&self, expense: Amount) -> Result<Self, GainsError> {
        if expense.precision() != self.precision {
            return Err(GainsError::Scope);
        }
        let value = match &self.value {
            ProceedsValue::Known(amount) => {
                ProceedsValue::Known(amount.checked_add(SignedAmount::Negative(expense))?)
            }
            ProceedsValue::Unknown { reference } => ProceedsValue::Unknown {
                reference: reference.clone(),
            },
        };
        Ok(Self {
            value,
            ..self.clone()
        })
    }
    #[doc = r" These proceeds increased by a known fiat `rebate`. Unknown proceeds stay unknown."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error when `rebate` has another precision or the addition overflows."]
    pub fn plus_rebate(&self, rebate: Amount) -> Result<Self, GainsError> {
        if rebate.precision() != self.precision {
            return Err(GainsError::Scope);
        }
        let value = match &self.value {
            ProceedsValue::Known(amount) => {
                ProceedsValue::Known(amount.checked_add(SignedAmount::NonNegative(rebate))?)
            }
            ProceedsValue::Unknown { reference } => ProceedsValue::Unknown {
                reference: reference.clone(),
            },
        };
        Ok(Self {
            value,
            ..self.clone()
        })
    }
    #[doc = r" Declared proceeds asset."]
    #[must_use]
    pub const fn asset(&self) -> AssetId {
        self.asset
    }
    #[doc = r" Declared minor-unit precision, including for unknown proceeds."]
    #[must_use]
    pub const fn precision(&self) -> u8 {
        self.precision
    }
    #[doc = r" Supplied total value or retained missing-value reason."]
    #[must_use]
    pub const fn value(&self) -> &ProceedsValue {
        &self.value
    }
    #[doc = r" Evidence for the supplied proceeds choice."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
}

#[doc = r" Exact signed difference. Calculated zero is always `Gain(0)`."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignedGain {
    #[doc = r" Nonnegative proceeds minus basis."]
    Gain(Amount),
    #[doc = r" Strictly positive basis minus proceeds in calculated results."]
    Loss(Amount),
}
impl SignedGain {
    #[doc = r" Exact signed difference. Calculated zero is always `Gain(0)`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`GainsError::Amount`] when subtraction overflows."]
    pub fn difference(proceeds: Amount, basis: Amount) -> Result<Self, GainsError> {
        if proceeds.value() >= basis.value() {
            Ok(Self::Gain(proceeds.checked_sub(basis)?))
        } else {
            Ok(Self::Loss(basis.checked_sub(proceeds)?))
        }
    }
}

#[doc = r" Where a gain row's units and cost come from."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowSource {
    #[doc = r" One acquisition lot: identity, times, evidence, custody and original basis."]
    Lot(Box<Acquisition>),
    #[doc = r" The pooled position of the disposal's location under an average method. It names no"]
    #[doc = r" acquisition, so the row has no acquisition time and no holding period."]
    Pool,
}

impl RowSource {
    #[doc = r" The acquisition lot, or `None` for a pooled row."]
    #[must_use]
    pub fn acquisition(&self) -> Option<&Acquisition> {
        match self {
            Self::Lot(acquisition) => Some(acquisition),
            Self::Pool => None,
        }
    }
}

#[doc = r" The units one gain row disposes of, where they come from and their cost."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowSelection {
    #[doc = r" An acquisition lot, or the pooled position."]
    pub source: RowSource,
    #[doc = r" Satoshis disposed of by this row, at precision three."]
    pub quantity: Amount,
    #[doc = r" Cost of these satoshis, or the retained unknown-basis reference."]
    pub basis: Basis,
}

impl From<LotSelection> for RowSelection {
    fn from(selection: LotSelection) -> Self {
        Self {
            source: RowSource::Lot(Box::new(selection.acquisition)),
            quantity: selection.quantity,
            basis: selection.basis,
        }
    }
}

#[doc = r" One selected acquisition or pooled position with exact allocated proceeds."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GainRow {
    pub(super) selection: RowSelection,
    pub(super) proceeds: ProceedsValue,
    pub(super) gain: Option<SignedGain>,
}
impl GainRow {
    #[doc = r" Source, quantity and selected cost."]
    #[must_use]
    pub const fn selection(&self) -> &RowSelection {
        &self.selection
    }
    #[doc = r" Exact allocated proceeds or missing-value reason."]
    #[must_use]
    pub const fn proceeds(&self) -> &ProceedsValue {
        &self.proceeds
    }
    #[doc = r" Difference of proceeds and cost, for either leg, when both are known."]
    #[must_use]
    pub const fn gain(&self) -> Option<SignedGain> {
        self.gain
    }
}

#[doc = r" Validated immutable calculation retaining the caller's entire disposal."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisposalGains {
    pub(super) scope: PoolScope,
    pub(super) disposal: Disposal,
    pub(super) totals: LotTotals,
    pub(super) leg: DisposalLeg,
    pub(super) proceeds: Proceeds,
    pub(super) rows: Vec<GainRow>,
}
impl DisposalGains {
    #[doc = r" Owner pool and declared units of the calculation."]
    #[must_use]
    pub const fn scope(&self) -> &PoolScope {
        &self.scope
    }
    #[doc = r" The disposal; validation does not authenticate its history."]
    #[must_use]
    pub const fn disposal(&self) -> &Disposal {
        &self.disposal
    }
    #[doc = r" Quantity and known and unknown basis of every row together."]
    #[must_use]
    pub const fn totals(&self) -> &LotTotals {
        &self.totals
    }
    #[doc = r" Distinct disposition identity within an event."]
    #[must_use]
    pub const fn leg(&self) -> DisposalLeg {
        self.leg
    }
    #[doc = r" Caller-supplied total proceeds and evidence."]
    #[must_use]
    pub const fn proceeds(&self) -> &Proceeds {
        &self.proceeds
    }
    #[doc = r" Rows in selection order."]
    #[must_use]
    pub fn rows(&self) -> &[GainRow] {
        &self.rows
    }
}

#[doc = r" Presentation period, independent of supporting inventory history."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GainsRange {
    pub(super) start: Option<Timestamp>,
    pub(super) end: Option<Timestamp>,
}
impl GainsRange {
    #[doc = r" Constructs an inclusive-start, exclusive-end period; equal bounds are empty."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a start after the end."]
    pub fn try_new(start: Option<Timestamp>, end: Option<Timestamp>) -> Result<Self, GainsError> {
        if matches!((start, end), (Some(a), Some(b)) if a > b) {
            return Err(GainsError::Range);
        }
        Ok(Self { start, end })
    }
    #[doc = r" An unbounded presentation period."]
    #[must_use]
    pub const fn all() -> Self {
        Self {
            start: None,
            end: None,
        }
    }
    #[doc = r" Inclusive start."]
    #[must_use]
    pub const fn start(&self) -> Option<Timestamp> {
        self.start
    }
    #[doc = r" Exclusive end."]
    #[must_use]
    pub const fn end(&self) -> Option<Timestamp> {
        self.end
    }
    #[doc = r" Reports whether `at` lies within this half-open presentation period."]
    #[must_use]
    pub fn contains(self, at: Timestamp) -> bool {
        self.start.is_none_or(|start| at >= start) && self.end.is_none_or(|end| at < end)
    }
}

#[doc = r" Explicit per-disposal and retained coverage bounds; no lifetime row buffer."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GainsLimits {
    pub(super) rows: usize,
    pub(super) issues: usize,
    pub(super) disposals: u64,
    pub(super) total_rows: u64,
}
impl GainsLimits {
    #[doc = r" Constructs positive per-disposal, coverage, input and emitted-row limits."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects any zero limit."]
    pub const fn try_new(
        max_rows_per_disposal: usize,
        max_coverage_issues: usize,
        max_disposals: u64,
        max_total_rows: u64,
    ) -> Result<Self, GainsError> {
        if max_rows_per_disposal == 0
            || max_coverage_issues == 0
            || max_disposals == 0
            || max_total_rows == 0
        {
            return Err(GainsError::Limit);
        }
        Ok(Self {
            rows: max_rows_per_disposal,
            issues: max_coverage_issues,
            disposals: max_disposals,
            total_rows: max_total_rows,
        })
    }

    #[doc = r" Per-disposal selection row limit."]
    #[must_use]
    pub const fn rows(&self) -> usize {
        self.rows
    }

    #[doc = r" Maximum retained coverage issues."]
    #[must_use]
    pub const fn issues(&self) -> usize {
        self.issues
    }

    #[doc = r" Maximum accepted disposal count."]
    #[must_use]
    pub const fn disposals(&self) -> u64 {
        self.disposals
    }

    #[doc = r" Maximum emitted gain rows across the stream."]
    #[must_use]
    pub const fn total_rows(&self) -> u64 {
        self.total_rows
    }
}

#[doc = r" Invalid calculation input or permanently invalid stream."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GainsError {
    #[doc = r" Scope or precision differs."]
    #[error("realized gains scope or precision mismatch")]
    Scope,
    #[doc = r" Public inventory outcome fields contradict each other."]
    #[error("invalid disposal selection or totals")]
    Outcome,
    #[doc = r" A positive configured resource bound was exceeded or missing."]
    #[error("realized gains resource limit exceeded or zero")]
    Limit,
    #[doc = r" Invalid presentation range or incompatible opening cursor."]
    #[error("realized gains range is incompatible with history origin")]
    Range,
    #[doc = r" Observed disposition order is not strict."]
    #[error("realized gains dispositions are not strictly ordered")]
    Order,
    #[doc = r" Any earlier projection failure invalidates the stream."]
    #[error("realized gains stream has failed; replay required")]
    StreamFailed,
    #[doc = r" Exact money arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
    #[doc = r" A row count did not fit the 64-bit limit domain."]
    #[error("realized gains row count conversion failed: {0}")]
    RowCount(#[from] std::num::TryFromIntError),
    #[doc = r" A disposal could not be constructed from the applied outcome; carries the inventory error text."]
    #[error("disposal construction failed: {0}")]
    Disposal(String),
}

impl From<LotError> for GainsError {
    fn from(error: LotError) -> Self {
        Self::Disposal(error.to_string())
    }
}
