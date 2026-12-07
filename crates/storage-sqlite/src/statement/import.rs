#![doc = r" Import of a statement file into the archive."]

use super::apply::apply_event;
use super::{event_at, sql};
use crate::api::StorageError;
use crate::api::statement::{ImportStatementRequest, StatementImportCommit};
use crate::archive::{
    ChainCheckpoint, CheckpointTransaction, LiquidCheckpoint, validate_chain_checkpoint,
    validate_liquid_checkpoint, write_liquid_records, write_statement_chain_records,
};
use clams_journal::statement::{StatementDisposition, StatementEventOutcome};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

#[derive(serde::Deserialize)]
struct PolicyNetwork {
    context: ContextNetwork,
}
#[derive(serde::Deserialize)]
struct ContextNetwork {
    network: String,
}

impl crate::SqliteStorage {
    #[doc = r" Atomically retains the file, its parsed rows, its interpretations and derived"]
    #[doc = r" transfer facts in one commit. Re-importing an identical file without"]
    #[doc = r" correction expectations changes nothing."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects stale expectations, invalid provenance or conflicting endpoint ownership."]
    pub fn import_statement(
        &mut self,
        request: &ImportStatementRequest,
    ) -> Result<StatementImportCommit, StorageError> {
        self.apply_statement(request, None)
    }

    #[doc = "Retains the statement and its native chain facts under one revision."]
    #[doc = "# Errors"]
    #[doc = "Rejects stale root state, mismatched wallet or network, or invalid checkpoint inputs."]
    pub fn import_onchain_statement(
        &mut self,
        request: &ImportStatementRequest,
        chain: &ChainCheckpoint,
        expected: Revision,
    ) -> Result<StatementImportCommit, StorageError> {
        validate_chain_checkpoint(chain)?;
        self.apply_statement(request, Some((NativeCheckpoint::Bitcoin(chain), expected)))
    }

    #[doc = "Atomically retains a Liquid statement and its validated native checkpoint."]
    #[doc = "# Errors"]
    #[doc = "Rejects stale root state or incompatible wallet, network or chain facts."]
    pub fn import_liquid_statement(
        &mut self,
        request: &ImportStatementRequest,
        checkpoint: &LiquidCheckpoint,
        expected: Revision,
    ) -> Result<StatementImportCommit, StorageError> {
        validate_liquid_checkpoint(checkpoint)?;
        self.apply_statement(
            request,
            Some((NativeCheckpoint::Liquid(checkpoint), expected)),
        )
    }

    fn apply_statement(
        &mut self,
        request: &ImportStatementRequest,
        chain: Option<(NativeCheckpoint<'_>, Revision)>,
    ) -> Result<StatementImportCommit, StorageError> {
        request.validate()?;
        let wallet = request
            .archive
            .wallet_id
            .parse::<ConnectionId>()
            .map_err(StorageError::invalid_because("invalid statement wallet"))?;
        let mut writer =
            CheckpointTransaction::begin(&mut self.connection, "importing statement", wallet)?;
        let transaction = writer.transaction();
        if let Some((checkpoint, expected)) = chain {
            checkpoint.guard(transaction, request, wallet, expected)?;
        } else if let Some(network) = request.network {
            guard_network(transaction, wallet, &network.to_string())?;
        }
        let corrected = request
            .events
            .iter()
            .any(|change| change.expected_revision.is_some());
        let existing = super::archive_at(transaction, &request.archive.id)?;
        if let Some(existing) = &existing
            && !corrected
        {
            return Ok(StatementImportCommit {
                revision: existing.revision,
                imported: false,
                outcomes: Vec::new(),
            });
        }
        let revision = crate::api::next_revision(crate::read_root(transaction)?.data_revision)?;
        if existing.is_none() {
            super::lifecycle::guard_archive(transaction, &request.archive.wallet_id)?;
            crate::catalogue::claim_statement_archive(
                transaction,
                wallet,
                &request.archive.source,
                &request.original,
            )?;
            store_file(transaction, request, revision)?;
        }
        let (outcomes, _scopes) = apply_events(transaction, request, revision)?;
        let archive_rows = if let Some((checkpoint, _)) = chain {
            checkpoint.write(transaction)?
        } else {
            0
        };
        writer.record_rows(
            request
                .rows
                .len()
                .saturating_add(request.events.len())
                .saturating_add(archive_rows),
        );
        let committed = writer.commit()?;
        Ok(StatementImportCommit {
            revision: committed,
            imported: true,
            outcomes,
        })
    }
}

#[derive(Clone, Copy)]
enum NativeCheckpoint<'a> {
    Bitcoin(&'a ChainCheckpoint),
    Liquid(&'a LiquidCheckpoint),
}

impl NativeCheckpoint<'_> {
    fn guard(
        self,
        connection: &Transaction<'_>,
        request: &ImportStatementRequest,
        wallet: ConnectionId,
        expected: Revision,
    ) -> Result<(), StorageError> {
        let actual = crate::read_root(connection)?.data_revision;
        if actual != expected {
            return Err(StorageError::InvalidInput(
                "root data changed during onchain import; retry the import".into(),
            ));
        }
        let network = match self {
            Self::Bitcoin(checkpoint) => guard_bitcoin(request, wallet, checkpoint)?,
            Self::Liquid(checkpoint) => guard_liquid(request, wallet, checkpoint)?,
        };
        guard_network(connection, wallet, &network)
    }

    fn write(self, transaction: &Transaction<'_>) -> Result<usize, StorageError> {
        match self {
            Self::Bitcoin(checkpoint) => write_statement_chain_records(transaction, checkpoint),
            Self::Liquid(checkpoint) => write_liquid_records(
                transaction,
                checkpoint,
                crate::archive::HeaderSource::Statement,
            ),
        }
    }
}

fn guard_bitcoin(
    request: &ImportStatementRequest,
    wallet: ConnectionId,
    checkpoint: &ChainCheckpoint,
) -> Result<String, StorageError> {
    if checkpoint.connection_id != wallet || Some(checkpoint.network) != request.network {
        return Err(StorageError::InvalidInput(
            "onchain statement and chain checkpoint must use the same wallet and network".into(),
        ));
    }
    if !checkpoint.prevouts.is_empty()
        || !checkpoint.cursors.is_empty()
        || !checkpoint.removed_transactions.is_empty()
        || checkpoint.frontier.is_some()
        || checkpoint.completion.is_some()
        || checkpoint.full_pass.is_some()
    {
        return Err(StorageError::InvalidInput(
            "onchain statement may only attach chain facts and wallet scripts".into(),
        ));
    }
    Ok(checkpoint.network.to_string())
}

fn guard_liquid(
    request: &ImportStatementRequest,
    wallet: ConnectionId,
    checkpoint: &LiquidCheckpoint,
) -> Result<String, StorageError> {
    let binding: PolicyNetwork = serde_json::from_str(&request.archive.policy_binding).map_err(
        StorageError::invalid_because("invalid Liquid statement network"),
    )?;
    let genesis = checkpoint.network.parse::<elements::BlockHash>().map_err(
        StorageError::invalid_because("invalid Liquid checkpoint genesis hash"),
    )?;
    if checkpoint.connection_id != wallet
        || request.network.is_some()
        || binding.context.network != checkpoint.network
        || genesis.to_string() != checkpoint.network
    {
        return Err(StorageError::InvalidInput(
            "Liquid statement and chain checkpoint must use the same wallet and genesis hash"
                .into(),
        ));
    }
    if !checkpoint.cursors.is_empty()
        || !checkpoint.removed_transactions.is_empty()
        || checkpoint.frontier.is_some()
        || checkpoint.completion.is_some()
        || checkpoint.full_pass.is_some()
    {
        return Err(StorageError::InvalidInput(
            "Liquid statement may only attach chain facts and wallet scripts".into(),
        ));
    }
    Ok(checkpoint.network.clone())
}

fn store_file(
    connection: &Connection,
    request: &ImportStatementRequest,
    revision: Revision,
) -> Result<(), StorageError> {
    let archive = &request.archive;
    let wallet_id: ConnectionId = archive.wallet_id.parse().map_err(|error| {
        StorageError::InvalidInput(format!("invalid statement wallet id: {error}"))
    })?;
    connection
        .execute(
            "INSERT INTO statement_files(id,wallet_id,source,policy_binding,imported_at_ms,revision,file) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                archive.id,
                crate::codec::connection_blob(wallet_id),
                archive.source,
                archive.policy_binding,
                archive.imported_at_millis,
                revision.0,
                request.original
            ],
        )
        .map_err(sql)?;
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO statement_rows(file_id,row_number,ambiguous,record) VALUES(?1,?2,?3,?4)",
        )
        .map_err(sql)?;
    for row in &request.rows {
        let tagged = crate::codec::encode_record_blob(
            clams_source::RecordEncoding::OpaqueBytes,
            &row.record,
        );
        insert
            .execute(params![archive.id, row.row_number, row.ambiguous, tagged])
            .map_err(sql)?;
    }
    Ok(())
}

fn apply_events(
    connection: &Connection,
    request: &ImportStatementRequest,
    revision: Revision,
) -> Result<
    (
        Vec<StatementEventOutcome>,
        std::collections::BTreeSet<String>,
    ),
    StorageError,
> {
    let mut scopes = std::collections::BTreeSet::new();
    let mut archives = std::collections::BTreeMap::new();
    let mut outcomes = Vec::with_capacity(request.events.len());
    for change in &request.events {
        let (changed, event_id) = apply_event(connection, change, revision, &mut archives)?;
        scopes.extend(changed);
        let actual = event_at(connection, &event_id)?
            .ok_or_else(|| StorageError::Corruption("missing statement outcome".into()))?;
        outcomes.push(StatementEventOutcome {
            event_id,
            review: matches!(
                actual.event.disposition,
                StatementDisposition::Review { .. }
            ),
        });
    }
    Ok((outcomes, scopes))
}

fn guard_network(
    connection: &Transaction<'_>,
    wallet: ConnectionId,
    network: &str,
) -> Result<(), StorageError> {
    let stores_network: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM connections WHERE id=?1 AND kind IN ('custom','address','xpub','descriptor','liquid-descriptor'))",
            params![crate::codec::connection_blob(wallet)],
            |row| row.get(0),
        )
        .map_err(sql)?;
    if stores_network {
        crate::archive::guard_import_network(connection, wallet, network)?;
        crate::archive::write_network(connection, wallet, network)?;
        return Ok(());
    }
    let binding: Option<String> = connection.query_row(
        "SELECT policy_binding FROM statement_files WHERE wallet_id=?1 ORDER BY revision,id LIMIT 1",
        [crate::codec::connection_blob(wallet)], |row| row.get(0),
    ).optional().map_err(sql)?;
    let Some(binding) = binding else {
        return Ok(());
    };
    let previous: PolicyNetwork = serde_json::from_str(&binding)
        .map_err(|error| StorageError::backend("reading retained statement network", error))?;
    if previous.context.network != network {
        return Err(StorageError::InvalidInput(
            "statement network differs from this connection; import it into a separate connection"
                .to_owned(),
        ));
    }
    Ok(())
}
