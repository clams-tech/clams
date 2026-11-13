#![doc = r" Pure provider-reference identity and ambiguity shared by import and archive."]
use super::RiverImportError;
use clams_ledger::ConnectionId;
use clams_source::river::RiverRow;
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn event_id(wallet: ConnectionId, archive_id: &str, row: &RiverRow) -> String {
    if let Some(id) = source_event_id(wallet, row) {
        return id;
    }

    let digest = Sha256::digest(archive_id.as_bytes());
    format!("river-review:{digest:x}:{}", row.provenance.row_number)
}

pub(crate) fn source_event_id(wallet: ConnectionId, row: &RiverRow) -> Option<String> {
    let reference = row.reference_code.as_ref()?;
    let source = format!("river:account-activity:{reference}");
    (source.len() <= clams_journal::transfer::MAX_TRANSFER_ID_BYTES
        && clams_ledger::JournalId::new(&source).is_ok())
    .then(|| format!("{wallet}:{source}"))
}

pub(crate) fn row_binding(row: &RiverRow) -> Result<String, RiverImportError> {
    serde_json::to_string(&(&row.reference_code, &row.outcome)).map_err(Into::into)
}

#[doc = r" The caller bounds the decoded archive before collecting its identities."]
pub(crate) fn conflicts<'a>(
    wallet: ConnectionId,
    archive_id: &str,
    rows: impl IntoIterator<Item = &'a RiverRow>,
) -> Result<BTreeSet<String>, RiverImportError> {
    let mut meanings = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for row in rows {
        let id = event_id(wallet, archive_id, row);
        let meaning = row_binding(row)?;
        if meanings
            .get(&id)
            .is_some_and(|previous| previous != &meaning)
        {
            conflicts.insert(id.clone());
        }
        meanings.insert(id, meaning);
    }
    Ok(conflicts)
}
