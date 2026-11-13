#![doc = r" Bounded native accounting assertions supporting existing economic sources."]
#![doc = r""]
#![doc = r" These facts attest exact native account changes, not custody, settlement, or"]
#![doc = r" protocol state. Callers retain source evidence and establish explicit links"]
#![doc = r" to already constructed accounting legs. This module never creates postings."]
mod reconcile;
pub use reconcile::{ExpectedMovement, MovementSupport, reconcile_group};

#[doc = r" Maximum number of records in either side of one reconciliation group."]
pub const MAX_GROUP_RECORDS: usize = 256;
#[doc = r" Maximum UTF-8 byte length of every opaque identifier."]
pub const MAX_ID_BYTES: usize = 256;

#[doc = r" Native identity within one immutable caller-bound source snapshot."]
#[doc = r""]
#[doc = r" Stream names distinguish native index namespaces. Canonical audit order is"]
#[doc = r" lexicographic stream name then numeric index, not event time. Indices may skip"]
#[doc = r" because native streams may include other accounts. The caller must bind stream"]
#[doc = r" names and cursor scope to an authenticated source; changing those names cannot"]
#[doc = r" be detected as a replay here."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MovementKey {
    #[doc = r" Native stream/index namespace, including the record kind if necessary."]
    pub stream: String,
    #[doc = r" Stable native record identity, not an ordinal assigned during import."]
    #[doc = r" Zero is allowed; source adapters enforce native-specific index ranges."]
    pub index: u64,
}

#[doc = r" An exact native account assertion, with no implied economic classification."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movement {
    #[doc = r" Stable scoped native identity."]
    pub key: MovementKey,
    #[doc = r" Native account identity, explicitly bound by the caller."]
    pub account: String,
    #[doc = r" Native credit increasing this account, in millisatoshis."]
    pub credit_msat: u64,
    #[doc = r" Native debit decreasing this account, in millisatoshis."]
    pub debit_msat: u64,
    #[doc = r" Separately reported fee; `None` means missing evidence, not zero."]
    #[doc = r" This is descriptive and is never deducted again from the balance."]
    pub fee_msat: Option<u64>,
}

impl Movement {
    fn validate(&self) -> Result<(), MovementReview> {
        validate_id(&self.key.stream)?;
        validate_id(&self.account)
    }
}

fn validate_id(value: &str) -> Result<(), MovementReview> {
    if value.is_empty()
        || value.trim() != value
        || value.chars().any(char::is_control)
        || value.len() > MAX_ID_BYTES
    {
        Err(MovementReview::Identifier)
    } else {
        Ok(())
    }
}

#[doc = r" Typed reasons for retaining evidence for review without applying it."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MovementReview {
    #[doc = r" An identifier is empty or exceeds the byte bound."]
    #[error("invalid movement identifier")]
    Identifier,
    #[doc = r" A reconciliation group exceeds the fixed record bound."]
    #[error("movement group resource limit exceeded")]
    ResourceLimit,
    #[doc = r" One native key has contradictory facts or accounting links."]
    #[error("conflicting native movement identity")]
    ConflictingIdentity,
    #[doc = r" An expected native movement is absent."]
    #[error("expected movement is missing")]
    MissingMovement,
    #[doc = r" Evidence does not have an explicitly identified expected leg."]
    #[error("unexpected native movement")]
    UnexpectedMovement,
    #[doc = r" Explicitly linked native and expected amounts differ."]
    #[error("movement amounts differ")]
    Amount,
    #[doc = r" Exact fee evidence is absent or differs."]
    #[error("movement fee evidence differs or is missing")]
    Fee,
    #[doc = r" One existing economic leg was assigned more than one native identity."]
    #[error("economic leg is linked more than once")]
    DuplicateLeg,
    #[doc = r" A movement belongs to another native account."]
    #[error("native movement account differs")]
    Account,
    #[doc = r" Input violates canonical identity ordering; older replays are rejected."]
    #[error("movement is outside canonical source order")]
    Ordering,
    #[doc = r" Exact signed arithmetic would exceed its representation."]
    #[error("movement balance arithmetic overflow")]
    Overflow,
}
