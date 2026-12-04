#![doc = "The fork point and vanished rows of a reorg, found with indexed archive reads."]

use std::collections::BTreeMap;

use bitcoin::{Network, Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{MAX_PAGE_ROWS, SqliteStorage, WatchedScript, api::StorageError};

#[doc = "Stored headers compared with the provider per round trip when searching for a fork."]
const FORK_PROBE: usize = 256;

#[doc = "First height after the highest stored header at or below `ceiling` the provider still agrees with."]
#[doc = ""]
#[doc = "`hashes_at` returns the provider's block hash at each height, in order. Rows below the returned"]
#[doc = "height sit in blocks both chains share; only rows at or above it can have moved or vanished."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the archive read or `hashes_at` fails."]
pub(crate) fn fork_start<E: From<StorageError>>(
    store: &SqliteStorage,
    network: Network,
    mut ceiling: u32,
    mut hashes_at: impl FnMut(&[u32]) -> Result<Vec<[u8; 32]>, E>,
) -> Result<u32, E> {
    loop {
        let stored = store.chain_headers_descending(network, ceiling, FORK_PROBE)?;
        let Some((lowest, _)) = stored.last() else {
            return Ok(0);
        };
        let heights: Vec<u32> = stored.iter().map(|(height, _)| *height).collect();
        let provider = hashes_at(&heights)?;
        if let Some((height, _)) = stored
            .iter()
            .zip(&provider)
            .find(|((_, hash), current)| *current == hash)
            .map(|(row, _)| row)
        {
            return Ok(height.saturating_add(1));
        }
        match lowest.checked_sub(1) {
            Some(next) => ceiling = next,
            None => return Ok(0),
        }
    }
}

#[doc = "The connection's stored transactions at or above `from` that `seen` no longer lists."]
#[doc = ""]
#[doc = "Reads the rows at those heights page by page through the archive's height index."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the archive read fails."]
pub(crate) fn vanished(
    store: &SqliteStorage,
    connection: ConnectionId,
    network: Network,
    from: u32,
    seen: &BTreeMap<Txid, u32>,
) -> Result<Vec<Txid>, StorageError> {
    let mut removed = Vec::new();
    let mut after = from
        .checked_sub(1)
        .map(|below| (below, Txid::from_byte_array([u8::MAX; 32])));
    loop {
        let page = store.chain_history_page(connection, network, after, MAX_PAGE_ROWS)?;
        let Some(last) = page.last() else {
            return Ok(removed);
        };
        after = Some((last.height, last.txid));
        removed.extend(
            page.iter()
                .map(|row| row.txid)
                .filter(|txid| !seen.contains_key(txid)),
        );
    }
}

#[doc = "Cursor-driven pagination across `connection`'s stored watched scripts."]
pub(crate) struct WatchedPages {
    connection: ConnectionId,
    after: Option<(u32, u32)>,
    done: bool,
}

impl WatchedPages {
    #[doc = "Starts paging watched scripts of `connection` from the beginning."]
    #[must_use]
    pub(crate) const fn new(connection: ConnectionId) -> Self {
        Self {
            connection,
            after: None,
            done: false,
        }
    }

    #[doc = "Fetches the next bounded page of watched scripts, or `None` when exhausted."]
    pub(crate) fn next_page(
        &mut self,
        store: &SqliteStorage,
    ) -> Result<Option<Vec<WatchedScript>>, StorageError> {
        if self.done {
            return Ok(None);
        }
        let page = store.watched_scripts_page(self.connection, self.after, MAX_PAGE_ROWS)?;
        let Some(last) = page.last() else {
            self.done = true;
            return Ok(None);
        };
        self.after = Some((last.member, last.index));
        Ok(Some(page))
    }
}
