#![doc = r" Reads of stored chain headers, highest first."]

use crate::api::StorageError;
use bitcoin::Network;
use rusqlite::params;

use super::chain_read::page_limit;
use crate::SqliteStorage;
use crate::codec::map_sql_error;

impl SqliteStorage {
    #[doc = "Reads up to `limit` stored `(height, hash)` pairs at or below `height`, highest first."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above the page bound."]
    pub fn chain_headers_descending(
        &self,
        network: Network,
        height: u32,
        limit: usize,
    ) -> Result<Vec<(u32, [u8; 32])>, StorageError> {
        let limit = page_limit(limit)?;
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT height, hash FROM chain_headers WHERE network = ?1 AND height <= ?2 \
                 ORDER BY height DESC LIMIT ?3",
            )
            .map_err(|error| map_sql_error("reading chain headers", error))?;
        let rows = statement
            .query_map(params![network.to_string(), height, limit], |row| {
                Ok((row.get::<_, u32>(0)?, row.get::<_, [u8; 32]>(1)?))
            })
            .map_err(|error| map_sql_error("reading chain headers", error))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| map_sql_error("reading chain headers", error))
    }
}
