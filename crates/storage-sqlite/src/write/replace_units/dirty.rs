#![doc = "Deletes the stored journals of dirty units and decides which planned journals belong to them."]

use super::Unit;
use crate::api::StorageError;
use crate::codec::map_sql_error;
use crate::journal;
use crate::journal::onchain_network;
use clams_journal::JournalEnvelope;
use clams_journal::artifact::DirtyUnits;

#[doc = "Whether a planned journal belongs to a dirty unit: its own unit is dirty, or it is an on-chain journal of a"]
#[doc = "dirty network."]
pub(in crate::write) fn contains(
    dirty: &DirtyUnits,
    envelope: &JournalEnvelope,
    unit: &Unit,
) -> bool {
    if dirty.units.contains(&(unit.kind, unit.key.clone())) {
        return true;
    }
    onchain_network(
        envelope.origin().canonical_kind(),
        envelope.origin().canonical_entity_id(),
    )
    .is_some_and(|network| dirty.networks.contains(&network))
}

#[doc = "Deletes every stored journal, posting and journal index row of the dirty units, and the instruments of"]
#[doc = "deleted connections no posting names any more."]
pub(in crate::write) fn delete_units(
    transaction: &rusqlite::Connection,
    dirty: &DirtyUnits,
) -> Result<(), StorageError> {
    journal::dirty_set::mark(transaction, dirty)?;
    journal::rollups::subtract_dirty_journals(transaction)?;
    transaction
        .execute_batch(
            "DELETE FROM postings WHERE journal_key IN (SELECT journal_key FROM dirty_journals); \
             DELETE FROM journals WHERE journal_key IN (SELECT journal_key FROM dirty_journals);",
        )
        .map_err(|error| map_sql_error("deleting the journals of dirty units", error))?;
    crate::write::deletion::release_instruments(transaction)?;
    journal::dirty_set::clear(transaction)
}
