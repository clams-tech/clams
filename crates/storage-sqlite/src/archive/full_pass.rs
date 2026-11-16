#![doc = r" Full resync passes: the revision mark that restamps every row a pass writes, and the removal of the rows it did not return."]

use crate::api::StorageError;
use clams_ledger::Revision;
use rusqlite::{Transaction, params};

use super::chain_write::{record_removals, run};
use crate::write::to_sql_u64;

#[doc = "One checkpoint of a full resync pass over its connection's whole provider history."]
#[doc = ""]
#[doc = "Every connection row the checkpoint writes is stamped with the checkpoint's revision even when"]
#[doc = "its content is unchanged, so once the pass has run to its end the connection's rows stamped at"]
#[doc = "or below `mark` are exactly the rows the provider no longer returned."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FullPass {
    #[doc = "The root data revision when the pass started; every row the connection held then is stamped at or below it."]
    pub mark: Revision,
    #[doc = "Whether this checkpoint ends a complete pass and so also removes the connection's rows stamped at or below `mark`."]
    pub finish: bool,
}

#[doc = "Every archive table that keeps per-connection provider rows with a revision stamp."]
const STAMPED_TABLES: [&str; 11] = [
    "connection_transactions",
    "ln_invoices",
    "ln_payments",
    "ln_htlcs",
    "ln_forwards",
    "ln_channel_moves",
    "ln_chain_moves",
    "ln_channels",
    "nwc_transactions",
    "phoenixd_payments",
    "plugin_records",
];

#[doc = "The stamp at or below which an upsert rewrites an unchanged row: the pass's mark, or zero outside a pass,"]
#[doc = "which no stored row has."]
pub(super) fn restamp_through(pass: Option<FullPass>) -> Result<i64, StorageError> {
    to_sql_u64(pass.map_or(0, |pass| pass.mark.0), "full resync mark")
}

#[doc = "Removes the connection's rows a finishing pass did not stamp, records the removal, and returns how"]
#[doc = "many rows it deleted. Does nothing for a checkpoint that does not finish a pass."]
pub(super) fn remove_unreturned(
    transaction: &Transaction<'_>,
    connection: [u8; 16],
    pass: Option<FullPass>,
) -> Result<usize, StorageError> {
    let Some(pass) = pass.filter(|pass| pass.finish) else {
        return Ok(0);
    };
    let mark = restamp_through(Some(pass))?;
    let mut removed = 0_usize;
    for table in STAMPED_TABLES {
        removed = removed.saturating_add(run(
            transaction,
            "removing rows a full resync did not return",
            &format!("DELETE FROM {table} WHERE connection_id = ?1 AND revision <= ?2"),
            params![connection, mark],
        )?);
    }
    record_removals(transaction, connection, removed)?;
    Ok(removed)
}

#[doc = "Deletes every stored cursor of the connection when `pass` finishes, before the finishing checkpoint"]
#[doc = "stores the cursors the pass reached, and returns how many it deleted."]
#[doc = ""]
#[doc = "A stream that returned nothing during the pass has no cursor to store, so it starts again from the"]
#[doc = "provider's first index: an old cursor would skip the items of a node whose indexes restarted."]
pub(super) fn clear_cursors(
    transaction: &Transaction<'_>,
    connection: [u8; 16],
    pass: Option<FullPass>,
) -> Result<usize, StorageError> {
    if !pass.is_some_and(|pass| pass.finish) {
        return Ok(0);
    }
    run(
        transaction,
        "clearing the cursors a full resync replaces",
        "DELETE FROM source_cursors WHERE connection_id = ?1",
        params![connection],
    )
}
