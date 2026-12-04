#![doc = r" A connection's stored policy."]

use crate::api::connection_policy::{ConnectionPolicy, StoredConnectionPolicy};
use crate::api::{StorageError, WriteMode};
use clams_bitcoin::policy::PolicyResolution;
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use crate::codec::{connection_blob, map_sql_error};
use crate::write::{begin_write, bump_revision, commit_traced};

pub(super) fn read(
    connection: &Connection,
    id: ConnectionId,
) -> Result<Option<StoredConnectionPolicy>, StorageError> {
    let row: Option<(u64, Vec<u8>)> = connection
        .query_row(
            "SELECT revision, record FROM connection_policies WHERE connection_id = ?1",
            params![connection_blob(id)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| map_sql_error("reading connection policy", error))?;
    row.map(|(revision, record)| {
        Ok(StoredConnectionPolicy {
            revision: Revision(revision),
            policy: ConnectionPolicy::decode(&record)?,
        })
    })
    .transpose()
}

impl crate::SqliteStorage {
    #[doc = "Stores `policy` as the connection's whole policy and returns its revision and whether it changed."]
    #[doc = ""]
    #[doc = "A changed policy's revision is one more than the previous one (one for the first policy) and the root"]
    #[doc = "revision advances in the same commit. A policy equal to the stored one writes nothing and returns"]
    #[doc = "the stored revision. Report-only profitability changes keep current journals usable;"]
    #[doc = "pending changes to journal-affecting choices still require processing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the connection is not registered or the database refuses the write."]
    pub fn set_connection_policy(
        &mut self,
        connection_id: ConnectionId,
        policy: &ConnectionPolicy,
    ) -> Result<(Revision, bool), StorageError> {
        let transaction = begin_write(&mut self.connection, "storing connection policy")?;
        registered(&transaction, connection_id)?;
        if let Some(stored) = read(&transaction, connection_id)?
            && stored.policy == *policy
        {
            return Ok((stored.revision, false));
        }
        let revision = write(&transaction, connection_id, policy)?;
        commit_traced(transaction, 1)
            .map_err(|error| map_sql_error("committing connection policy", error))?;
        Ok((revision, true))
    }

    #[doc = "Patches one Bitcoin choice into the latest policy in one immediate transaction."]
    #[doc = "Returns the current or written revision and whether the policy differs."]
    #[doc = "Unrelated choices are retained, and an identical policy does not advance revisions. [`WriteMode::DryRun`] returns the current revision, zero when no policy is stored."]
    #[doc = "# Errors"]
    #[doc = "Returns an unregistered connection, invalid stored policy or write failure without changes."]
    pub fn resolve_bitcoin_policy(
        &mut self,
        connection_id: ConnectionId,
        txid: &str,
        resolution: &PolicyResolution,
        mode: WriteMode,
        validate: fn(
            ConnectionId,
            &clams_bitcoin::policy::BitcoinWalletPolicy,
        ) -> Result<(), String>,
    ) -> Result<(Revision, bool), StorageError> {
        let dry_run = matches!(mode, WriteMode::DryRun);
        if dry_run {
            return proposal(&self.connection, connection_id, txid, resolution, validate)
                .map(|(stored, changed)| (stored.revision, changed));
        }
        let transaction = begin_write(&mut self.connection, "resolving Bitcoin policy")?;
        let (proposed, changed) =
            proposal(&transaction, connection_id, txid, resolution, validate)?;
        if changed {
            let revision = write(&transaction, connection_id, &proposed.policy)?;
            commit_traced(transaction, 1)
                .map_err(|error| map_sql_error("committing Bitcoin policy", error))?;
            return Ok((revision, true));
        }
        Ok((proposed.revision, false))
    }
}

fn proposal(
    connection: &Connection,
    connection_id: ConnectionId,
    txid: &str,
    resolution: &PolicyResolution,
    validate: fn(ConnectionId, &clams_bitcoin::policy::BitcoinWalletPolicy) -> Result<(), String>,
) -> Result<(StoredConnectionPolicy, bool), StorageError> {
    registered(connection, connection_id)?;
    let previous = read(connection, connection_id)?;
    let mut policy = previous
        .as_ref()
        .map(|stored| stored.policy.clone())
        .unwrap_or_default();
    let bitcoin = policy.bitcoin.get_or_insert_default();
    bitcoin.resolve(txid, resolution);
    validate(connection_id, bitcoin).map_err(StorageError::InvalidInput)?;
    let changed = previous
        .as_ref()
        .is_none_or(|stored| stored.policy != policy);
    let revision = previous.map_or(Revision(0), |stored| stored.revision);
    Ok((StoredConnectionPolicy { revision, policy }, changed))
}

fn write(
    connection: &Transaction<'_>,
    connection_id: ConnectionId,
    policy: &ConnectionPolicy,
) -> Result<Revision, StorageError> {
    validate_pegs(connection, connection_id, policy)?;
    let record = policy.encode()?;
    let previous = read(connection, connection_id)?;
    let mut journal_policy = policy.clone();
    journal_policy.lightning_profitability = None;
    let report_only = previous.as_ref().map_or_else(
        || journal_policy == ConnectionPolicy::default(),
        |stored| {
            let mut previous = stored.policy.clone();
            previous.lightning_profitability = None;
            previous == journal_policy
        },
    );
    let id = connection_blob(connection_id);
    let revision: u64 = connection
            .query_row(
                "INSERT INTO connection_policies(connection_id, revision, record) VALUES(?1, 1, ?2) \
                 ON CONFLICT(connection_id) DO UPDATE SET revision = revision + 1, record = excluded.record \
                 RETURNING revision",
                params![id, record],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("storing connection policy", error))?;
    if report_only {
        connection.execute(
            "UPDATE generation_sources SET policy_revision=?2 WHERE connection_id=?1 AND policy_revision=?3",
            params![id, revision, previous.map_or(0, |stored| stored.revision.0)],
        ).map_err(|error| map_sql_error("recording report-only policy revision", error))?;
    }
    bump_revision(connection)?;
    Ok(Revision(revision))
}

fn registered(connection: &Connection, connection_id: ConnectionId) -> Result<(), StorageError> {
    let registered: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connections WHERE id = ?1)",
            params![connection_blob(connection_id)],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("checking policy connection", error))?;
    if !registered {
        return Err(StorageError::MissingDependency(
            "connection is not registered".to_owned(),
        ));
    }
    Ok(())
}

fn validate_pegs(
    connection: &Connection,
    id: ConnectionId,
    policy: &ConnectionPolicy,
) -> Result<(), StorageError> {
    let Some(liquid) = &policy.liquid else {
        return Ok(());
    };
    let error = |error| map_sql_error("reading peg policies", error);
    let mut statement = connection
        .prepare("SELECT record FROM connection_policies WHERE connection_id<>?1")
        .map_err(error)?;
    let mut rows = statement
        .query(params![connection_blob(id)])
        .map_err(error)?;
    while let Some(row) = rows.next().map_err(error)? {
        if let Some(peer) =
            ConnectionPolicy::decode(&row.get::<_, Vec<u8>>(0).map_err(error)?)?.liquid
            && liquid.pegs.iter().any(|binding| {
                peer.pegs.iter().any(|other| {
                    binding.bitcoin_network == other.bitcoin_network
                        && binding.bitcoin_outpoint == other.bitcoin_outpoint
                        && binding != other
                })
            })
        {
            return Err(StorageError::InvalidInput("Liquid peg bindings repeat a Bitcoin outpoint across connections; bind each output to one Liquid endpoint".to_owned()));
        }
    }
    Ok(())
}
