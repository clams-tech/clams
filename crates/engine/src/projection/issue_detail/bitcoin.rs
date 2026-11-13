#![doc = r" Retained detail of Bitcoin archive outcome and transfer issues."]

use clams_journal::JournalOrigin;
use serde::{Deserialize, Serialize};

use super::super::ProjectionError;
use super::bitcoin_reason::{self, ConclusionReason, OutcomeReason, SpendIssue};

#[doc = r" Encodes a journal origin as its retained key: entity and kind joined by a NUL character."]
pub(in crate::projection) fn origin_key(origin: &JournalOrigin) -> String {
    format!(
        "{}\0{}",
        origin.canonical_entity_id(),
        origin.canonical_kind()
    )
}

#[doc = r" Decodes a retained origin key into its canonical journal origin."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a key that lacks the NUL separator or whose parts are not a canonical origin."]
pub fn journal_origin(key: &str) -> Result<JournalOrigin, ProjectionError> {
    let (entity, kind) = key.split_once('\0').ok_or(ProjectionError::InvalidRequest(
        "retained journal origin lacks its entity and kind",
    ))?;
    JournalOrigin::new(entity, kind).map_err(ProjectionError::invalid_because(
        "retained journal origin is not canonical",
    ))
}

#[doc = r" Persisted outcome of one Bitcoin transaction decision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::projection) struct RetainedBitcoinOutcome {
    #[doc = r" Displayed transaction identifier, when the outcome concerns one."]
    pub txid: Option<String>,
    #[doc = r" Canonical journal origin: entity and kind joined by a NUL character."]
    pub origin: Option<String>,
    #[doc = r" Decision family: ordinary, funding, closing, commitment, resolution or observed."]
    pub kind: String,
    #[doc = r" Disposition: posted, skipped, `needs_review` or failed."]
    pub disposition: String,
    #[doc = r" Domain reason the outcome did not post, in its serde form; null when it has none."]
    pub reason: serde_json::Value,
    #[doc = r" Input spends that hold the transaction for review, in check order."]
    pub spend_issues: Vec<SpendIssue>,
    #[doc = r" Posted journal identities; empty unless the disposition is posted."]
    pub journal_ids: Vec<String>,
}

impl RetainedBitcoinOutcome {
    pub(in crate::projection) fn validate(&self) -> Result<(), ProjectionError> {
        if !matches!(
            self.kind.as_str(),
            "ordinary" | "funding" | "closing" | "resolution" | "observed"
        ) || !matches!(
            self.disposition.as_str(),
            "posted" | "skipped" | "needs_review" | "failed"
        ) || (self.disposition == "posted" && self.journal_ids.is_empty())
            || (self.disposition != "posted" && !self.journal_ids.is_empty())
        {
            return Err(ProjectionError::InvalidRequest(
                "Bitcoin retained outcome is inconsistent",
            ));
        }
        if self.disposition == "posted" && (self.txid.is_none() || self.origin.is_none()) {
            return Err(ProjectionError::InvalidRequest(
                "Bitcoin posted outcome lacks transaction identity",
            ));
        }
        Ok(())
    }

    pub(in crate::projection) fn display(&self) -> Result<BitcoinOutcome, ProjectionError> {
        let (typed, reasons) = bitcoin_reason::decode(&self.disposition, &self.reason)?;
        Ok(BitcoinOutcome {
            txid: self.txid.clone(),
            origin: self.origin.clone(),
            kind: self.kind.clone(),
            disposition: self.disposition.clone(),
            reasons,
            spend_issues: self.spend_issues.clone(),
            journal_ids: self.journal_ids.clone(),
            typed,
        })
    }
}

#[doc = r" Safe display view of one retained Bitcoin transaction decision."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BitcoinOutcome {
    #[doc = r" Displayed transaction identifier, when the outcome concerns one."]
    pub txid: Option<String>,
    #[doc = r" Canonical journal origin: entity and kind joined by a NUL character."]
    pub origin: Option<String>,
    #[doc = r" Decision family: ordinary, funding, closing, commitment, resolution or observed."]
    pub kind: String,
    #[doc = r" Disposition: posted, skipped, `needs_review` or failed."]
    pub disposition: String,
    #[doc = r" Readable reasons the outcome did not post, in retained order; empty when it has none."]
    pub reasons: Vec<OutcomeReason>,
    #[doc = r" Input spends that hold the transaction for review, in check order."]
    pub spend_issues: Vec<SpendIssue>,
    #[doc = r" Posted journal identities; empty unless the disposition is posted."]
    pub journal_ids: Vec<String>,
    #[doc = r" Typed reason that policy remedies are chosen from."]
    #[serde(skip)]
    pub(crate) typed: Option<ConclusionReason>,
}
