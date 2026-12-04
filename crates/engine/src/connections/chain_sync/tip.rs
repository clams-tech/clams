#![doc = "How the provider's current tip relates to the tip the archive stored."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::{ChainHeader, ChainTip, SqliteStorage, api::StorageError};

#[doc = "How the provider's current tip relates to the tip the archive stored."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TipRelation {
    Unchanged,
    Advanced,
    Reorged,
}

#[doc = "Whether the header at the stored height must be fetched to compare hashes."]
pub(crate) const fn needs_stored_header(stored: ChainTip, current: &ChainHeader) -> bool {
    current.height > stored.height
}

#[doc = "Compares the provider's answer with what the same provider gave us before."]
#[doc = ""]
#[doc = "`at_stored` is the provider's header at the stored height when the tip moved forward."]
pub(crate) fn relate(
    stored: ChainTip,
    current: &ChainHeader,
    at_stored: Option<&ChainHeader>,
) -> TipRelation {
    if current.height < stored.height {
        return TipRelation::Reorged;
    }
    if current.height == stored.height {
        return if current.hash == stored.hash {
            TipRelation::Unchanged
        } else {
            TipRelation::Reorged
        };
    }
    match at_stored {
        Some(header) if header.hash == stored.hash => TipRelation::Advanced,
        Some(_) | None => TipRelation::Reorged,
    }
}

pub(crate) const fn chain_tip(header: &ChainHeader) -> ChainTip {
    ChainTip {
        height: header.height,
        hash: header.hash,
    }
}

#[doc = "Whether the connection holds archived transactions above its stored scan tip."]
#[doc = ""]
#[doc = "An interrupted refresh or full resync can commit rows above the stored tip; the next sync"]
#[doc = "must rescan rather than skip scripts or treat the tip as unchanged."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the archive query fails."]
pub(crate) fn has_rows_above_tip(
    store: &SqliteStorage,
    connection: ConnectionId,
    stored: Option<ChainTip>,
) -> Result<bool, StorageError> {
    let Some(tip) = stored else {
        return Ok(false);
    };
    Ok(store
        .max_connection_transaction_height(connection)?
        .is_some_and(|height| height > tip.height))
}

#[doc = "Relates `current` to `stored_tip`, checking for rows above tip and fetching `stored_tip.height` when needed."]
pub(crate) fn observe_tip_relation<E: From<StorageError>>(
    store: &SqliteStorage,
    connection: ConnectionId,
    stored_tip: Option<ChainTip>,
    current: &ChainHeader,
    fetch_at: impl FnOnce(u32) -> Result<Option<ChainHeader>, E>,
) -> Result<(TipRelation, bool), E> {
    if has_rows_above_tip(store, connection, stored_tip)? {
        return Ok((TipRelation::Reorged, false));
    }
    match stored_tip {
        Some(old) if needs_stored_header(old, current) => {
            let at_stored = fetch_at(old.height)?;
            Ok((relate(old, current, at_stored.as_ref()), true))
        }
        Some(old) => Ok((relate(old, current, None), false)),
        None => Ok((TipRelation::Advanced, false)),
    }
}
