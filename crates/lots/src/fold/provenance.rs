#![doc = "Journal evidence encoding and observed acquisition provenance of the postings fold."]

use crate::{Acquisition, Basis, EvidenceRef, LotError};

const JOURNAL: &str = "journal:";
const HISTORY_GAP: &str = "history-gap:";

pub(super) fn journal_evidence(id: &str) -> Result<EvidenceRef, LotError> {
    EvidenceRef::try_new(&format!("{JOURNAL}{id}"))
}

pub(super) fn history_gap(id: &str) -> Result<EvidenceRef, LotError> {
    EvidenceRef::try_new(&format!("{HISTORY_GAP}{id}"))
}

#[doc = "Returns the producing journal identity from evidence created by the postings fold."]
#[doc = "# Errors"]
#[doc = "Returns invalid-reference for evidence not produced by the postings fold."]
pub fn journal_evidence_id(evidence: &EvidenceRef) -> Result<&str, LotError> {
    evidence
        .as_str()
        .strip_prefix(JOURNAL)
        .filter(|id| !id.is_empty())
        .ok_or(LotError::InvalidReference)
}

#[doc = "Returns the observed acquisition journal, or absent for synthetic unfunded inventory."]
#[doc = "# Errors"]
#[doc = "Returns invalid-reference for an observed acquisition outside the postings fold."]
pub fn acquisition_journal_id(acquisition: &Acquisition) -> Result<Option<&str>, LotError> {
    if matches!(acquisition.basis(), Basis::Unknown { reference } if reference.as_str().starts_with(HISTORY_GAP))
    {
        return Ok(None);
    }
    journal_evidence_id(acquisition.evidence()).map(Some)
}
