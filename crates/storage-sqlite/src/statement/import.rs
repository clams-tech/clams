#![doc = r" Import of a statement file into the archive."]

use super::apply::apply_event;
use super::{event_at, sql};
use crate::api::StorageError;
use crate::api::statement::{ImportStatementRequest, StatementImportCommit};
use crate::archive::CheckpointTransaction;
use clams_journal::statement::{StatementDisposition, StatementEventOutcome};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use rusqlite::{Connection, params};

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
        request.validate()?;
        let wallet = request
            .archive
            .wallet_id
            .parse::<ConnectionId>()
            .map_err(StorageError::invalid_because("invalid statement wallet"))?;
        let mut writer =
            CheckpointTransaction::begin(&mut self.connection, "importing statement", wallet)?;
        let transaction = writer.transaction();
        guard_network(transaction, wallet, request.network)?;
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
        writer.record_rows(request.rows.len().saturating_add(request.events.len()));
        let committed = writer.commit()?;
        Ok(StatementImportCommit {
            revision: committed,
            imported: true,
            outcomes,
        })
    }
}

fn store_file(
    connection: &Connection,
    request: &ImportStatementRequest,
    revision: Revision,
) -> Result<(), StorageError> {
    let archive = &request.archive;
    connection
        .execute(
            "INSERT INTO statement_files(id,wallet_id,source,policy_binding,imported_at,revision,file) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                archive.id,
                archive.wallet_id,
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
        insert
            .execute(params![
                archive.id,
                row.row_number,
                row.ambiguous,
                row.record
            ])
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
    connection: &Connection,
    wallet: ConnectionId,
    network: Option<bitcoin::Network>,
) -> Result<(), StorageError> {
    use rusqlite::OptionalExtension as _;
    let Some(network) = network else {
        return Ok(());
    };
    let binding: Option<String> = connection.query_row(
        "SELECT policy_binding FROM statement_files WHERE wallet_id=?1 ORDER BY revision,id LIMIT 1",
        [wallet.to_string()], |row| row.get(0),
    ).optional().map_err(sql)?;
    let Some(binding) = binding else {
        return Ok(());
    };
    let previous: PolicyNetwork = serde_json::from_str(&binding)
        .map_err(|error| StorageError::backend("reading retained statement network", error))?;
    if previous.context.network != network.to_string() {
        return Err(StorageError::InvalidInput(
            "statement network differs from this connection; import it into a separate connection"
                .to_owned(),
        ));
    }
    Ok(())
}
