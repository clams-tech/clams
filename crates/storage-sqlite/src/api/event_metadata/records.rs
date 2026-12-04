#![doc = r" Event metadata records, account adjustments and BTC fiat overrides."]

use super::{
    AccountId, Decimal, Deserialize, EventId, EventNote, JournalId, LineId, MAX_DURABLE_COUNTER,
    Revision, Serialize, StorageError, Timestamp, account_id_serde, canonical_pair, decimal_serde,
    invalid, journal_id_serde, line_id_serde, optional_decimal_serde, timestamp_serde,
    validate_tags,
};

#[doc = r" Maximum UTF-8 bytes retained for one event note."]
pub const MAX_EVENT_NOTE_BYTES: usize = 512;
#[doc = r" Maximum exact tags attached to one source event."]
pub const MAX_EVENT_TAGS: usize = 256;
#[doc = r" Maximum UTF-8 bytes in one tag identity."]
pub const MAX_EVENT_TAG_BYTES: usize = 256;
#[doc = r" Maximum posting-account replacements attached to one source event."]
pub const MAX_EVENT_ACCOUNT_ADJUSTMENTS: usize = 1_000;

#[doc = r" A manual account replacement for one stable posting line."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EventAccountAdjustment {
    #[doc = "Journal containing the posting within this event."]
    #[serde(with = "journal_id_serde")]
    pub journal_id: JournalId,
    #[doc = r" Stable line within the source event."]
    #[serde(with = "line_id_serde")]
    pub line_id: LineId,
    #[doc = r" Effective account used by reports and account filters."]
    #[serde(with = "account_id_serde")]
    pub account_id: AccountId,
    #[doc = r" Time at which the adjustment was recorded."]
    #[serde(with = "timestamp_serde")]
    pub changed_at: Timestamp,
}

#[doc = r" An exact manual fiat rate quoted per one BTC."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EventBtcFiatOverride {
    #[doc = r" Positive exact fiat quantity per BTC."]
    #[serde(with = "decimal_serde")]
    pub rate: Decimal,
    #[doc = r" Canonical uppercase pair in `BTC-<FIAT>` form."]
    pub pair: String,
}

#[doc = r" Who bears transaction fees on an event classified as third-party custody."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CustodialFeePayer {
    #[doc = r" Fees are borne by the custodial funds and posted against the custodial liability."]
    #[default]
    Custodial,
    #[doc = r" Fees remain on their original owned and fee-expense accounts."]
    Owner,
}

impl CustodialFeePayer {
    #[doc = r" Stable lowercase spelling of this fee payer."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Custodial => "custodial",
            Self::Owner => "owner",
        }
    }
}

#[doc = r" Event-level third-party custody classification evaluated dynamically over the event's journals."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EventCustody {
    #[doc = r" Non-owned asset account within the Third-Party Custody subtree."]
    #[serde(with = "account_id_serde")]
    pub asset_account: AccountId,
    #[doc = r" Non-clearing liability account recording the custodial obligation."]
    #[serde(with = "account_id_serde")]
    pub liability_account: AccountId,
    #[doc = r" Whether fee postings are charged to the custodial liability or kept as owner expense."]
    pub fee_payer: CustodialFeePayer,
}

#[doc = r" Optional user-declared tax treatment for one source event."]
#[non_exhaustive]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventTaxTreatment {
    #[doc = r" Disposals from this event remove inventory with zero realized gain or loss"]
    #[doc = r" (for example, charitable donations, gifts out, or non-taxable transfers)."]
    NonRealization,
    #[doc = r" Disposals from this event settle with zero proceeds, realizing a capital loss"]
    #[doc = r" equal to the removed basis (for example, lost keys, theft, or worthless holdings)."]
    WriteOff,
    #[doc = r" Acquisitions from this event carry a donor or transferor's cost basis and"]
    #[doc = r" holding-period start date, with an optional FMV loss-basis floor (IRC s.1015)."]
    CarryoverBasis {
        #[doc = r" Non-negative exact total carryover cost basis in the pair's quote fiat."]
        #[serde(with = "decimal_serde")]
        basis: Decimal,
        #[doc = r" Canonical uppercase pair in `BTC-<FIAT>` form."]
        pair: String,
        #[doc = r" Inherited original acquisition timestamp for holding-period classification."]
        #[serde(with = "timestamp_serde")]
        acquired_at: Timestamp,
        #[doc = r" Optional FMV loss-basis floor strictly no greater than `basis`."]
        #[serde(default, with = "optional_decimal_serde")]
        loss_basis: Option<Decimal>,
    },
}

#[doc = r" One tag and the number of live metadata records carrying it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EventTagUse {
    #[doc = r" Normalized tag text."]
    pub tag: String,
    #[doc = r" Event records carrying the tag, including events without a current journal."]
    pub record_count: u64,
    #[doc = r" Orphaned event records carrying the tag."]
    pub orphaned_count: u64,
}

#[doc = "One tagged source event and its associations in the latest published journals."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TaggedEvent {
    #[doc = "Stable event identity, present once regardless of journal fan-out."]
    pub event_id: EventId,
    #[doc = "Whether a statement head, accounting issue or journal origin still names this event."]
    pub retained: bool,
    #[doc = "Associated journal IDs in stable ID order; empty for events without journals."]
    #[serde(serialize_with = "super::serialization::journal_ids")]
    pub journal_ids: Vec<JournalId>,
}

#[doc = r" Live presentation and report metadata for one immutable source event."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EventMetadata {
    #[doc = r" Stable event identity."]
    pub event_id: EventId,
    #[doc = r" Record revision; zero is reserved for a synthesized absent/default value."]
    pub revision: Revision,
    #[doc = r" Optional trimmed, control-free human note."]
    pub note: Option<String>,
    #[doc = r" Whether report projections omit this event."]
    pub excluded: bool,
    #[doc = r" Sorted unique exact tag identities."]
    pub tags: Vec<String>,
    #[doc = r" Sorted unique replacements keyed by journal and stable posting line identity."]
    pub account_adjustments: Vec<EventAccountAdjustment>,
    #[doc = r" Optional exact fiat valuation override."]
    pub btc_fiat_override: Option<EventBtcFiatOverride>,
    #[doc = r" Optional user-declared tax treatment for acquisitions or disposals."]
    #[serde(default)]
    pub tax_treatment: Option<EventTaxTreatment>,
    #[doc = r" Optional event-level third-party custody classification."]
    #[serde(default)]
    pub custody: Option<EventCustody>,
}

impl EventMetadata {
    #[doc = r" Returns empty live metadata for an event with no stored metadata record."]
    #[must_use]
    pub const fn empty(event_id: EventId) -> Self {
        Self {
            event_id,
            revision: Revision(0),
            note: None,
            excluded: false,
            tags: Vec::new(),
            account_adjustments: Vec::new(),
            btc_fiat_override: None,
            tax_treatment: None,
            custody: None,
        }
    }

    #[doc = "Returns account replacements for one journal belonging to this event."]
    pub fn adjustments_for<'a>(
        &'a self,
        journal_id: &'a JournalId,
    ) -> impl Iterator<Item = &'a EventAccountAdjustment> {
        self.account_adjustments
            .iter()
            .filter(move |item| &item.journal_id == journal_id)
    }

    #[doc = r" Reports whether the record holds any user decision that would be lost if the"]
    #[doc = r" record were dropped: tags, note, exclusion, fiat override, tax treatment, custody or account adjustments."]
    #[must_use]
    pub const fn carries_user_decisions(&self) -> bool {
        self.note.is_some()
            || self.excluded
            || !self.tags.is_empty()
            || !self.account_adjustments.is_empty()
            || self.btc_fiat_override.is_some()
            || self.tax_treatment.is_some()
            || self.custody.is_some()
    }

    #[doc = r" Validates canonical ordering, field bounds, and exact override values."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for invalid revision, note, tag, posting adjustment, or BTC/fiat override fields, including their size, ordering, and uniqueness bounds."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.revision.0 > MAX_DURABLE_COUNTER {
            return Err(invalid("event metadata revision exceeds the durable range"));
        }
        if let Some(note) = &self.note {
            EventNote::require_canonical(note)
                .map_err(|error| StorageError::InvalidInput(format!("journal note: {error}")))?;
        }
        validate_tags(&self.tags)?;
        if self.account_adjustments.len() > MAX_EVENT_ACCOUNT_ADJUSTMENTS {
            return Err(StorageError::LimitExceeded {
                resource: "journal account adjustments",
                maximum: crate::api::checked_size_u64(
                    MAX_EVENT_ACCOUNT_ADJUSTMENTS,
                    "journal account adjustment maximum",
                )?,
                actual: crate::api::checked_size_u64(
                    self.account_adjustments.len(),
                    "journal account adjustment count",
                )?,
            });
        }
        if self.account_adjustments.windows(2).any(|pair| {
            pair.first().zip(pair.get(1)).is_none_or(|(first, second)| {
                (&first.journal_id, &first.line_id) >= (&second.journal_id, &second.line_id)
            })
        }) {
            return Err(invalid(
                "journal account adjustments must be strictly ordered by journal and line ID",
            ));
        }
        if let Some(value) = &self.btc_fiat_override
            && (value.rate <= Decimal::ZERO || !canonical_pair(&value.pair))
        {
            return Err(invalid(
                "journal BTC-fiat override must be positive and use canonical BTC-<FIAT>",
            ));
        }
        if let Some(treatment) = &self.tax_treatment {
            validate_tax_treatment(treatment)?;
        }
        Ok(())
    }
}

fn validate_tax_treatment(treatment: &EventTaxTreatment) -> Result<(), StorageError> {
    let EventTaxTreatment::CarryoverBasis {
        basis,
        pair,
        loss_basis,
        ..
    } = treatment
    else {
        return Ok(());
    };
    if *basis < Decimal::ZERO || !canonical_pair(pair) {
        return Err(invalid(
            "carryover basis must be non-negative and use canonical BTC-<FIAT>",
        ));
    }
    if let Some(loss) = loss_basis
        && (*loss < Decimal::ZERO || *loss > *basis)
    {
        return Err(invalid(
            "carryover loss basis must be non-negative and no greater than carryover basis",
        ));
    }
    Ok(())
}
