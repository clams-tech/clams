#![doc = r" Stable Custom source identities and compact evidence bindings."]

use super::CustomImportError;
use clams_ledger::ConnectionId;
use clams_source::custom::{CustomReviewReason, CustomRow, CustomRowOutcome};
use sha2::{Digest, Sha256};
use std::io::Write;

const ROW_BINDING_DOMAIN: &str = "clams:custom-row-evidence:v1";

#[doc = r" Returns the canonical mapped source identity, when selection succeeded."]
pub(crate) fn canonical_source_id(row: &CustomRow) -> Option<&str> {
    row.source_id.as_deref()
}

#[doc = r" Returns the stable economic ID or immutable archive-local review ID."]
pub(crate) fn event_id(wallet: ConnectionId, archive_id: &str, row: &CustomRow) -> String {
    if let Some(id) = source_event_id(wallet, row) {
        return id;
    }
    let archive = Sha256::digest(archive_id.as_bytes());
    format!("custom-review:{archive:x}:{}", row.provenance.row_number)
}

pub(crate) fn source_event_id(wallet: ConnectionId, row: &CustomRow) -> Option<String> {
    let is_occurrence = matches!(
        row.outcome,
        CustomRowOutcome::Skipped
            | CustomRowOutcome::Review(CustomReviewReason::DuplicateSourceOccurrence(_))
    );
    if !is_occurrence && let Some(source_id) = canonical_source_id(row) {
        return Some(format!("{wallet}:{source_id}"));
    }
    None
}

pub(super) struct RowBinder([u8; 32]);

impl RowBinder {
    pub(super) fn new(canonical_policy_binding: &str) -> Self {
        Self(Sha256::digest(canonical_policy_binding.as_bytes()).into())
    }

    pub(super) fn bind(&self, row: &CustomRow) -> Result<String, CustomImportError> {
        struct HashWriter(Sha256);
        impl Write for HashWriter {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                Digest::update(&mut self.0, bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut writer = HashWriter(Sha256::new());
        serde_json::to_writer(
            &mut writer,
            &(
                ROW_BINDING_DOMAIN,
                &row.source_id,
                &row.evidence,
                &row.outcome,
                self.0,
            ),
        )?;
        Ok(format!("custom-row-v1:{:x}", writer.0.finalize()))
    }
}
