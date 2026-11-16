#![doc = r" Jurisdiction-neutral holding-period terms: labels a disposal from caller-chosen thresholds counted in local calendar days or months."]

use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use clams_ledger::Zone;
use clams_lots::{PeriodUnit, PolicyError, Threshold};

#[doc = r" Most terms one [`HoldingPeriods`] may define above its base term."]
pub const MAX_HOLDING_TERMS: usize = 4;
#[doc = r" Longest term label, in bytes."]
pub const MAX_TERM_LABEL_BYTES: usize = 32;

#[doc = r" Why a holding-period definition was rejected."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HoldingPeriodError {
    #[doc = r" A label is empty, too long or not lowercase ASCII letters, digits, `-` and `_`."]
    #[error(
        "holding-period label {0} must be 1 to {MAX_TERM_LABEL_BYTES} bytes of lowercase ASCII letters, digits, - and _, starting with a letter"
    )]
    Label(String),
    #[doc = r" A threshold's length, unit or boundary is invalid."]
    #[error(transparent)]
    Threshold(#[from] PolicyError),
    #[doc = r" No term, or more than [`MAX_HOLDING_TERMS`]."]
    #[error("holding periods must define 1 to {MAX_HOLDING_TERMS} terms above the base term")]
    TermCount,
    #[doc = r" Terms mix units or do not strictly lengthen in order."]
    #[error(
        "holding-period terms must share one unit and list strictly longer thresholds in order"
    )]
    Order,
    #[doc = r" Two terms, or a term and the base, share a label."]
    #[error("holding-period label {0} appears twice")]
    DuplicateLabel(String),
}

#[doc = r" A term's name, such as `short` or `long`: lowercase ASCII letters, digits, `-` and `_`."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TermLabel(String);

impl TermLabel {
    #[doc = r" The label text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for TermLabel {
    type Err = HoldingPeriodError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let valid = value.len() <= MAX_TERM_LABEL_BYTES
            && value
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_lowercase())
            && value.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
            });
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(HoldingPeriodError::Label(value.to_owned()))
        }
    }
}

impl fmt::Display for TermLabel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[doc = r" The length in months or days, for ordering terms of one unit."]
const fn span(threshold: Threshold) -> u32 {
    match threshold.unit() {
        PeriodUnit::Years => threshold.length().saturating_mul(12),
        PeriodUnit::Days | PeriodUnit::Months => threshold.length(),
    }
}

const fn counts_days(threshold: Threshold) -> bool {
    matches!(threshold.unit(), PeriodUnit::Days)
}

#[doc = r" A labelled term that starts once a holding meets its threshold."]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HoldingTerm {
    #[doc = r" The term's label."]
    pub label: TermLabel,
    #[doc = r" The holding length that starts the term."]
    pub threshold: Threshold,
}

#[doc = r" The terms a disposal can fall into: a base term for holdings that meet no threshold, then"]
#[doc = r" terms with strictly longer thresholds counted in one kind of unit (days, or months and years)."]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HoldingPeriods {
    base: TermLabel,
    terms: Vec<HoldingTerm>,
}

impl HoldingPeriods {
    #[doc = r" Validates the base label and the terms in order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`HoldingPeriodError::TermCount`] for no or too many terms,"]
    #[doc = r" [`HoldingPeriodError::Order`] when terms mix days with months or years or do not strictly"]
    #[doc = r" lengthen, and [`HoldingPeriodError::DuplicateLabel`] for a repeated label."]
    pub fn try_new(base: TermLabel, terms: Vec<HoldingTerm>) -> Result<Self, HoldingPeriodError> {
        if terms.is_empty() || terms.len() > MAX_HOLDING_TERMS {
            return Err(HoldingPeriodError::TermCount);
        }
        for pair in terms.windows(2) {
            let [shorter, longer] = pair else {
                continue;
            };
            let (shorter, longer) = (shorter.threshold, longer.threshold);
            if counts_days(shorter) != counts_days(longer) || span(shorter) >= span(longer) {
                return Err(HoldingPeriodError::Order);
            }
        }
        let mut labels = vec![&base];
        for term in &terms {
            if labels.contains(&&term.label) {
                return Err(HoldingPeriodError::DuplicateLabel(term.label.to_string()));
            }
            labels.push(&term.label);
        }
        Ok(Self { base, terms })
    }

    #[doc = r" The label of holdings that meet no threshold."]
    #[must_use]
    pub const fn base(&self) -> &TermLabel {
        &self.base
    }

    #[doc = r" The terms above the base, shortest threshold first."]
    #[must_use]
    pub fn terms(&self) -> &[HoldingTerm] {
        &self.terms
    }

    #[doc = r" The term of a lot acquired at `acquired` and disposed at `disposed`, both read as"]
    #[doc = r" calendar dates in `zone`: the longest term whose threshold the holding meets, else"]
    #[doc = r" the base term. A disposal before its acquisition meets no threshold."]
    #[must_use]
    pub fn classify(
        &self,
        acquired: DateTime<Utc>,
        disposed: DateTime<Utc>,
        zone: &Zone,
    ) -> &TermLabel {
        self.terms
            .iter()
            .rev()
            .find(|term| term.threshold.met(acquired, disposed, zone))
            .map_or(&self.base, |term| &term.label)
    }
}
