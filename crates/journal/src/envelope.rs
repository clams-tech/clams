#![doc = r" Immutable classification carried alongside opaque ledger identities."]

use clams_ledger::{JournalGroup, JournalId, Timestamp};
use thiserror::Error;

use crate::ActivityKind;

#[derive(Clone, Copy)]
pub(crate) enum PlanEventKind {
    Activity(ActivityKind),
    PaymentPart,
    Payment,
    Invoice,
    Forward,
    Deposit,
    Withdrawal,
    Charges,
}

#[doc = r" A validated caller-owned immutable event classification."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JournalKind(String);

#[doc = r" Stable canonical event identity and type which produced a journal."]
#[doc = r""]
#[doc = r" Canonical event identity is deliberately independent of the opaque journal"]
#[doc = r" identity because one canonical event may produce more than one journal."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JournalOrigin {
    canonical_entity_id: String,
    canonical_kind: String,
}

#[doc = r" An invalid canonical journal origin."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "journal origin fields must contain 1 to 4096 bytes without surrounding whitespace or control characters"
)]
pub struct JournalOriginError;

impl JournalOrigin {
    #[doc = r" Validates an explicit canonical event identity and type."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`JournalOriginError`] when either field is empty, untrimmed,"]
    #[doc = r" oversized, or contains a control character."]
    pub fn new(
        canonical_entity_id: impl Into<String>,
        canonical_kind: impl Into<String>,
    ) -> Result<Self, JournalOriginError> {
        let canonical_entity_id = canonical_entity_id.into();
        let canonical_kind = canonical_kind.into();
        if [&canonical_entity_id, &canonical_kind]
            .into_iter()
            .any(|value| {
                value.is_empty()
                    || value.len() > 4_096
                    || value.trim() != value
                    || value.chars().any(char::is_control)
            })
        {
            return Err(JournalOriginError);
        }
        Ok(Self {
            canonical_entity_id,
            canonical_kind,
        })
    }

    #[doc = r" Returns the canonical entity identity."]
    #[must_use]
    pub fn canonical_entity_id(&self) -> &str {
        &self.canonical_entity_id
    }

    #[doc = r" Returns the canonical entity kind."]
    #[must_use]
    pub fn canonical_kind(&self) -> &str {
        &self.canonical_kind
    }
}

#[doc = r" An empty, oversized, or control-character-containing classification."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("journal kind must contain 1 to 256 bytes without control characters")]
pub struct JournalKindError;

impl JournalKind {
    #[doc = r" All canonical journal kinds stored by production planners."]
    pub const CANONICAL_STORED: &'static [&'static str] = &[
        "receive",
        "send",
        "transfer",
        "consolidation",
        "bitcoin.mining",
        "invoice",
        "payment",
        "payment-part",
        "forward",
        "channel.open",
        "channel.push",
        "channel.splice",
        "channel.close",
        "channel.htlc_resolution",
        "channel.sweep",
        "channel.anchor",
        "channel.penalty",
        "channel.penalty_loss",
        "channel.rounding",
        "managed.receive",
        "managed.send",
        "managed.transfer",
        "managed.mining_payout",
        "managed.interest_payout",
        "deposit",
        "withdrawal",
        "charges",
        "liquid.receive",
        "liquid.send",
        "liquid.transfer",
        "liquid.consolidation",
        "liquid.issuance",
        "liquid.peg",
        "trade",
    ];

    #[doc = r" Whether `kind` is one of the canonical stored journal kinds."]
    #[must_use]
    pub fn is_canonical_stored(kind: &str) -> bool {
        Self::CANONICAL_STORED.contains(&kind)
    }

    #[doc = r" Validates an explicit kind, independently of the journal identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for empty, oversized, or control-character-containing kinds."]
    pub fn new(kind: impl Into<String>) -> Result<Self, JournalKindError> {
        let kind = kind.into();
        if kind.is_empty() || kind.len() > 256 || kind.chars().any(char::is_control) {
            return Err(JournalKindError);
        }
        Ok(Self(kind))
    }

    pub(crate) fn from_plan_kind(kind: PlanEventKind) -> Self {
        let value = match kind {
            PlanEventKind::Activity(activity) => activity.as_str(),
            PlanEventKind::PaymentPart => "payment-part",
            PlanEventKind::Payment => "payment",
            PlanEventKind::Invoice => "invoice",
            PlanEventKind::Forward => "forward",
            PlanEventKind::Deposit => "deposit",
            PlanEventKind::Withdrawal => "withdrawal",
            PlanEventKind::Charges => "charges",
        };
        Self(value.to_owned())
    }

    #[doc = r" Returns the exact immutable classification."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[doc = r" Searchable source-derived context attached to one journal."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalSourceDetails {
    #[doc = r" Invoice or payment memo/description when provided by the source."]
    pub memo: Option<String>,
    #[doc = r" Source-assigned invoice or payment label (e.g. CLN label) when provided."]
    pub label: Option<String>,
    #[doc = r" Lowercase 64-hex Lightning payment hash when the event is a Lightning invoice or payment."]
    pub payment_hash: Option<String>,
    #[doc = r" Primary external recipient address on an on-chain spend when derivable."]
    pub counterparty_address: Option<String>,
}

impl JournalSourceDetails {
    #[doc = r" Returns whether every optional source detail is absent."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.memo.is_none()
            && self.label.is_none()
            && self.payment_hash.is_none()
            && self.counterparty_address.is_none()
    }

    #[doc = r" Fills any absent field in `self` from `other`."]
    pub fn merge_missing(&mut self, other: &Self) {
        if self.memo.is_none() {
            self.memo.clone_from(&other.memo);
        }
        if self.label.is_none() {
            self.label.clone_from(&other.label);
        }
        if self.payment_hash.is_none() {
            self.payment_hash.clone_from(&other.payment_hash);
        }
        if self.counterparty_address.is_none() {
            self.counterparty_address
                .clone_from(&other.counterparty_address);
        }
    }
}

#[doc = r" A complete ledger journal with its explicit immutable event classification."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEnvelope {
    journal: JournalGroup,
    kind: JournalKind,
    origin: JournalOrigin,
    details: JournalSourceDetails,
}

impl JournalEnvelope {
    #[doc = r" Combines a balanced journal and a validated explicit kind."]
    #[must_use]
    pub const fn new(journal: JournalGroup, kind: JournalKind, origin: JournalOrigin) -> Self {
        Self {
            journal,
            kind,
            origin,
            details: JournalSourceDetails {
                memo: None,
                label: None,
                payment_hash: None,
                counterparty_address: None,
            },
        }
    }
    #[doc = r" Attaches searchable source-derived details to this journal."]
    #[must_use]
    pub fn with_details(mut self, details: JournalSourceDetails) -> Self {
        self.details = details;
        self
    }
    #[doc = r" Returns the searchable source-derived details attached to this journal."]
    #[must_use]
    pub const fn details(&self) -> &JournalSourceDetails {
        &self.details
    }
    #[doc = r" Returns the complete immutable ledger journal."]
    #[must_use]
    pub const fn journal(&self) -> &JournalGroup {
        &self.journal
    }
    #[doc = r" Returns the explicit immutable classification."]
    #[must_use]
    pub const fn kind(&self) -> &JournalKind {
        &self.kind
    }
    #[doc = r" Returns the explicit canonical event origin."]
    #[must_use]
    pub const fn origin(&self) -> &JournalOrigin {
        &self.origin
    }
    #[doc = r" Returns the opaque stable journal identity."]
    #[must_use]
    pub const fn id(&self) -> &JournalId {
        self.journal.id()
    }
    #[doc = r" Returns the accounting event time."]
    #[must_use]
    pub const fn timestamp(&self) -> Timestamp {
        self.journal.timestamp()
    }
    #[doc = r" Returns the complete posting group."]
    #[must_use]
    pub fn postings(&self) -> &[clams_ledger::Posting] {
        self.journal.postings()
    }
    #[doc = r" The same journal with each posting's instrument replaced by `place(instrument)`."]
    #[must_use]
    pub fn map_instruments(
        mut self,
        place: impl Fn(clams_ledger::Instrument) -> clams_ledger::Instrument,
    ) -> Self {
        self.journal = self.journal.map_instruments(place);
        self
    }
    #[doc = r" Takes the ledger journal, explicitly discarding classification."]
    #[must_use]
    pub fn into_journal(self) -> JournalGroup {
        self.journal
    }
    #[doc = r" Takes the ledger journal and its source-derived details."]
    #[must_use]
    pub fn into_journal_and_details(self) -> (JournalGroup, JournalSourceDetails) {
        (self.journal, self.details)
    }
}
