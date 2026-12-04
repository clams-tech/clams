#![doc = r" Reads of a connection's scan frontier and per-member resume points."]

use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, params};

use super::super::chain_checkpoint::{
    ChainTip, Coverage, FrontierMember, FrontierUpdate, StopReason,
};
use super::read_u32;
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "A connection's stored scan frontier."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredFrontier {
    #[doc = "Per-member resume points, tip, coverage and stop reason."]
    pub frontier: FrontierUpdate,
    #[doc = "Time the scan last reached a complete answer, in Unix seconds."]
    pub completed_at: Option<u64>,
}

fn corrupt(what: &str) -> StorageError {
    StorageError::Corruption(format!("stored {what} is malformed"))
}

impl SqliteStorage {
    #[doc = "Loads a connection's scan frontier and member resume points, if any were stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or malformed stored codes."]
    pub fn load_scan_frontier(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<StoredFrontier>, StorageError> {
        let connection = connection_blob(connection_id);
        let header = self
            .connection
            .query_row(
                "SELECT tip_height, tip_hash, coverage, stop_reason, completed_at FROM scan_frontier WHERE connection_id = ?1",
                params![connection],
                |row| {
                    Ok((
                        row.get::<_, Option<u32>>(0)?,
                        row.get::<_, Option<[u8; 32]>>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, Option<u64>>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| map_sql_error("reading scan frontier", error))?;
        let Some((height, hash, coverage, stop_reason, completed_at)) = header else {
            return Ok(None);
        };
        let tip = height
            .zip(hash)
            .map(|(height, hash)| ChainTip { height, hash });
        let frontier = FrontierUpdate {
            members: self.load_frontier_members(&connection)?,
            tip,
            coverage: Coverage::from_code(coverage).ok_or_else(|| corrupt("coverage"))?,
            stop_reason: StopReason::from_code(stop_reason)
                .ok_or_else(|| corrupt("stop reason"))?,
        };
        Ok(Some(StoredFrontier {
            frontier,
            completed_at,
        }))
    }

    fn load_frontier_members(
        &self,
        connection: &[u8; 16],
    ) -> Result<Vec<FrontierMember>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT member, next_index, unused_gap FROM scan_frontier_members WHERE connection_id = ?1 ORDER BY member",
            )
            .map_err(|error| map_sql_error("reading frontier members", error))?;
        let mut rows = statement
            .query(params![connection])
            .map_err(|error| map_sql_error("reading frontier members", error))?;
        let mut members = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading frontier members", error))?
        {
            members.push(FrontierMember {
                member: read_u32(row, 0, "frontier member")?,
                next_index: read_u32(row, 1, "frontier index")?,
                unused_gap: read_u32(row, 2, "frontier gap")?,
            });
        }
        Ok(members)
    }
}
