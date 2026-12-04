#![doc = "Brings the on-chain movements of wallet and Address connections up to date from the chain archive."]

use bitcoin::hashes::Hash as _;
use clams_storage_sqlite::{
    HistoryEntry, MovementLinkKind, ONCHAIN_TRANSACTION_ORIGIN, PreparedMovement, SqliteStorage,
};

use super::scope::ChainArchiveScope;
use crate::projection::dirty::{MovementRefresh, Scope};
use crate::{Engine, ProjectionError};

const PAGE_ROWS: usize = 500;

impl Engine {
    #[doc = "Brings the on-chain movements of every active wallet and Address connection up to date as the"]
    #[doc = "scope of the build requires: all of them, only those of transactions stamped after the active"]
    #[doc = "generation, or none."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when an archive row cannot be read or decoded."]
    pub(crate) fn prepare_onchain_movements(
        &mut self,
        build: &Scope,
    ) -> Result<(), ProjectionError> {
        for scope in self.chain_archive_scopes()? {
            prepare_movements(
                &mut self.store,
                &scope,
                build.movement_refresh(scope.connection_id),
            )?;
        }
        Ok(())
    }

    fn chain_archive_scopes(&self) -> Result<Vec<ChainArchiveScope>, ProjectionError> {
        let read = self.read().map_err(ProjectionError::SourceStorage)?;
        let mut scopes = Vec::new();
        let mut cursor = None;
        loop {
            let page = read
                .connection_descriptors(
                    cursor.as_ref(),
                    clams_storage_sqlite::api::PageLimit::default(),
                )
                .map_err(ProjectionError::SourceStorage)?;
            for descriptor in page.items {
                if descriptor.connection.state != clams_storage_sqlite::api::ConnectionState::Active
                {
                    continue;
                }
                let id = descriptor.connection.id;
                let scope = match descriptor.connection.kind {
                    clams_storage_sqlite::api::ConnectionKind::Descriptor
                    | clams_storage_sqlite::api::ConnectionKind::XPub => self
                        .wallet_chain_scope(id)
                        .map_err(ProjectionError::invalid_because(
                            "wallet chain archive scope is unavailable",
                        ))?,
                    clams_storage_sqlite::api::ConnectionKind::Address => self
                        .address_chain_scope(id)
                        .map_err(ProjectionError::invalid_because(
                            "Address chain archive scope is unavailable",
                        ))?,
                    clams_storage_sqlite::api::ConnectionKind::CoreLn
                    | clams_storage_sqlite::api::ConnectionKind::Lnd
                    | clams_storage_sqlite::api::ConnectionKind::Nwc
                    | clams_storage_sqlite::api::ConnectionKind::Phoenix
                    | clams_storage_sqlite::api::ConnectionKind::Custom
                    | clams_storage_sqlite::api::ConnectionKind::River
                    | clams_storage_sqlite::api::ConnectionKind::LiquidDescriptor
                    | clams_storage_sqlite::api::ConnectionKind::Phoenixd
                    | clams_storage_sqlite::api::ConnectionKind::Plugin
                    | _ => None,
                };
                if let Some(scope) = scope {
                    scopes.push(scope);
                }
            }
            cursor = page.next;
            if cursor.is_none() {
                return Ok(scopes);
            }
        }
    }
}

#[doc = "How a page of prepared movements reaches the store."]
#[derive(Clone, Copy, PartialEq)]
enum Write {
    #[doc = "The connection holds none of them: insert."]
    Append,
    #[doc = "The connection may hold them already: rewrite only those that differ."]
    Sync,
    #[doc = "The page's archive rows were restamped: replace their movements."]
    Replace,
}

#[doc = "Brings the connection's on-chain movements and link keys up to date: all of them, or only those of the"]
#[doc = "transactions stamped after the revision of a stamped refresh, whose movements are replaced. A full refresh"]
#[doc = "rewrites only the movements that differ from the archive and drops any movement the archive no longer has."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when an archive row cannot be read or decoded, or the write fails."]
pub(super) fn prepare_movements(
    store: &mut SqliteStorage,
    scope: &ChainArchiveScope,
    refresh: MovementRefresh,
) -> Result<(), ProjectionError> {
    let connection_id = scope.connection_id;
    match refresh {
        MovementRefresh::Skip => Ok(()),
        MovementRefresh::Stamped(revision) => {
            write_pages(store, scope, revision, Write::Replace).map(|_| ())
        }
        MovementRefresh::Full => {
            let held = store
                .count_movements(connection_id)
                .map_err(ProjectionError::SourceStorage)?;
            let mode = if held == 0 {
                Write::Append
            } else {
                Write::Sync
            };
            let written = write_pages(store, scope, 0, mode)?;
            let now_held = store
                .count_movements(connection_id)
                .map_err(ProjectionError::SourceStorage)?;
            if now_held == written {
                return Ok(());
            }
            store
                .clear_movements(connection_id)
                .map_err(ProjectionError::SourceStorage)?;
            write_pages(store, scope, 0, Write::Append).map(|_| ())
        }
    }
}

fn write_pages(
    store: &mut SqliteStorage,
    scope: &ChainArchiveScope,
    stamped_after: u64,
    mode: Write,
) -> Result<u64, ProjectionError> {
    let connection_id = scope.connection_id;
    let mut written = 0_u64;
    let mut after = None;
    loop {
        let page = store
            .chain_history_stamped_page(
                connection_id,
                scope.network,
                stamped_after,
                after,
                PAGE_ROWS,
            )
            .map_err(ProjectionError::SourceStorage)?;
        let Some((stamp, last)) = page.last() else {
            return Ok(written);
        };
        after = Some((*stamp, last.txid));
        let movements = page
            .iter()
            .map(|(_, entry)| onchain_movement(entry))
            .collect::<Result<Vec<_>, _>>()?;
        written = written.saturating_add(u64::try_from(movements.len()).unwrap_or(u64::MAX));
        write_page(store, connection_id, &movements, mode)?;
    }
}

fn write_page(
    store: &mut SqliteStorage,
    connection_id: clams_ledger::ConnectionId,
    movements: &[PreparedMovement],
    mode: Write,
) -> Result<(), ProjectionError> {
    let stored = match mode {
        Write::Append => store.append_movements(connection_id, movements),
        Write::Sync => store.sync_movements(connection_id, movements),
        Write::Replace => {
            let ids = movements
                .iter()
                .map(|movement| movement.movement_id.clone())
                .collect::<Vec<_>>();
            store
                .remove_movements(connection_id, &ids)
                .and_then(|()| store.append_movements(connection_id, movements))
        }
    };
    stored.map_err(ProjectionError::SourceStorage)
}

fn onchain_movement(entry: &HistoryEntry) -> Result<PreparedMovement, ProjectionError> {
    let block = entry.block.ok_or(ProjectionError::InvalidRequest(
        "archived transaction has no stored header",
    ))?;
    let txid = entry.txid.to_byte_array().to_vec();
    let transaction: bitcoin::Transaction = bitcoin::consensus::deserialize(&entry.bytes).map_err(
        ProjectionError::invalid_because("an archived transaction does not decode"),
    )?;
    let mut link_keys = vec![(MovementLinkKind::Txid, txid.clone())];
    let parents: std::collections::BTreeSet<Vec<u8>> = transaction
        .input
        .iter()
        .map(|input| input.previous_output.txid.to_byte_array().to_vec())
        .collect();
    link_keys.extend(
        parents
            .into_iter()
            .map(|parent| (MovementLinkKind::Spends, parent)),
    );
    Ok(PreparedMovement {
        movement_id: txid.clone(),
        origin_kind: ONCHAIN_TRANSACTION_ORIGIN,
        origin_id: txid,
        occurred_at: u64::from(block.time),
        link_keys,
    })
}
