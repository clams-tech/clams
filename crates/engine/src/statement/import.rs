#![doc = "Statement file identity shared by every importer."]

use super::{Original, StatementImportOutcome, StatementImportReceipt};
use clams_journal::statement::{
    StatementArchive, StatementDisposition, StatementEventRecord, StatementSourceRow,
};
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::statement::{
    ImportStatementRequest, StatementEventChange, StatementImportCommit,
};
use sha2::{Digest, Sha256};

use super::StatementEventDisposition;

#[doc = r" The identity facts of one statement file, shared by every importer."]
pub(crate) struct FileIdentity<'a> {
    pub(crate) source: &'a str,
    pub(crate) wallet: ConnectionId,
    pub(crate) policy_binding: &'a str,
    pub(crate) original: &'a [u8],
}

impl FileIdentity<'_> {
    #[doc = r" Lowercase hex SHA-256 over source, wallet, policy and original bytes."]
    pub(crate) fn archive_id(&self) -> String {
        let mut digest = Sha256::new();
        for part in [
            self.source.as_bytes(),
            self.wallet.to_string().as_bytes(),
            self.policy_binding.as_bytes(),
        ] {
            digest.update(u64::try_from(part.len()).unwrap_or(u64::MAX).to_be_bytes());
            digest.update(part);
        }
        digest.update(self.original);
        format!("{:x}", digest.finalize())
    }
}

#[doc = r" Everything one statement import commits."]
pub(crate) struct ImportPlan {
    pub(crate) layout_index: usize,
    pub(crate) archive: StatementArchive,
    pub(crate) original: Vec<u8>,
    pub(crate) rows: Vec<StatementSourceRow>,
    pub(crate) events: Vec<StatementEventChange>,
    pub(crate) now_millis: i64,
}

#[doc = r" One parsed row with the identity classification its family computed."]
pub(crate) fn source_row(
    original: &Original,
    ambiguous: bool,
) -> Result<StatementSourceRow, serde_json::Error> {
    Ok(StatementSourceRow {
        row_number: original.row_number(),
        ambiguous,
        record: serde_json::to_vec(original)?,
    })
}

#[doc = r" The archive metadata of a decoded file."]
pub(crate) fn archive(identity: &FileIdentity<'_>, imported_at_millis: i64) -> StatementArchive {
    StatementArchive {
        id: identity.archive_id(),
        source: identity.source.to_owned(),
        wallet_id: identity.wallet.to_string(),
        policy_binding: identity.policy_binding.to_owned(),
        imported_at_millis,
    }
}

#[doc = r" The receipt for a file that is already imported and needs no correction."]
pub(crate) fn already_imported(
    store: &clams_storage_sqlite::SqliteStorage,
    archive_id: &str,
) -> Result<Option<StatementImportReceipt>, StorageError> {
    Ok(store
        .read_view()?
        .statement_archive(archive_id)?
        .map(|record| StatementImportReceipt {
            archive_id: archive_id.to_owned(),
            revision: record.revision,
            imported: false,
            event_ids: Vec::new(),
            review_rows: 0,
            outcomes: Vec::new(),
        }))
}

#[doc = r" Commits the whole plan once and reports the committed outcomes."]
pub(crate) fn commit(
    store: &mut clams_storage_sqlite::SqliteStorage,
    plan: ImportPlan,
) -> Result<StatementImportReceipt, StorageError> {
    commit_plan(store, plan, None)
}

#[doc = "Commits one onchain statement and the native rows it authorizes."]
pub(crate) fn commit_onchain(
    store: &mut clams_storage_sqlite::SqliteStorage,
    plan: ImportPlan,
    chain: &clams_storage_sqlite::ChainCheckpoint,
    expected: clams_ledger::Revision,
) -> Result<StatementImportReceipt, StorageError> {
    commit_plan(store, plan, Some(Native::Bitcoin(chain, expected)))
}

#[doc = "Commits one Liquid statement and the native rows it authorizes."]
pub(crate) fn commit_liquid(
    store: &mut clams_storage_sqlite::SqliteStorage,
    plan: ImportPlan,
    chain: &clams_storage_sqlite::LiquidCheckpoint,
    expected: Revision,
) -> Result<StatementImportReceipt, StorageError> {
    commit_plan(store, plan, Some(Native::Liquid(chain, expected)))
}

#[derive(Clone, Copy)]
enum Native<'chain> {
    Bitcoin(&'chain clams_storage_sqlite::ChainCheckpoint, Revision),
    Liquid(&'chain clams_storage_sqlite::LiquidCheckpoint, Revision),
}

fn commit_plan(
    store: &mut clams_storage_sqlite::SqliteStorage,
    plan: ImportPlan,
    chain: Option<Native<'_>>,
) -> Result<StatementImportReceipt, StorageError> {
    let archive_id = plan.archive.id.clone();
    let requested: Vec<String> = plan
        .events
        .iter()
        .map(|change| change.event.id.clone())
        .collect();
    let network =
        crate::projection::policy_network(&plan.archive.source, &plan.archive.policy_binding)
            .map_err(|error| StorageError::backend("reading statement network", error))?
            .map(|network| {
                network
                    .parse::<bitcoin::Network>()
                    .map_err(StorageError::invalid_because("invalid statement network"))
            })
            .transpose()?;
    let mut request = ImportStatementRequest::new(plan.archive, plan.original, plan.now_millis)
        .with_rows(plan.rows)
        .with_events(plan.events);
    if let Some(network) = network {
        request = request.with_network(network);
    }
    let committed = match chain {
        Some(Native::Bitcoin(checkpoint, expected)) => {
            store.import_onchain_statement(&request, checkpoint, expected)?
        }
        Some(Native::Liquid(checkpoint, expected)) => {
            store.import_liquid_statement(&request, checkpoint, expected)?
        }
        None => store.import_statement(&request)?,
    };
    receipt(&store.read_view()?, archive_id, &requested, &committed)
}

fn receipt(
    read: &clams_storage_sqlite::SqliteReadView,
    archive_id: String,
    requested: &[String],
    committed: &StatementImportCommit,
) -> Result<StatementImportReceipt, StorageError> {
    let review_rows = committed
        .outcomes
        .iter()
        .filter(|outcome| outcome.review)
        .count();
    let outcomes = requested
        .iter()
        .zip(&committed.outcomes)
        .map(|(requested_id, outcome)| {
            let target = required_event(read, requested_id)?;
            let current = if outcome.event_id == *requested_id {
                target.clone()
            } else {
                required_event(read, &outcome.event_id)?
            };
            Ok(StatementImportOutcome {
                requested_event_id: requested_id.clone(),
                current_target_revision: target.revision,
                current_target_disposition: disposition(&target.event.disposition),
                outcome_event_id: outcome.event_id.clone(),
                current_outcome_revision: current.revision,
                outcome_review_at_application: outcome.review,
                current_outcome_disposition: disposition(&current.event.disposition),
            })
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    let mut event_ids: Vec<String> = committed
        .outcomes
        .iter()
        .map(|outcome| outcome.event_id.clone())
        .collect();
    event_ids.sort();
    Ok(StatementImportReceipt {
        archive_id,
        revision: committed.revision,
        imported: committed.imported,
        event_ids,
        review_rows,
        outcomes,
    })
}

fn required_event(
    read: &clams_storage_sqlite::SqliteReadView,
    id: &str,
) -> Result<StatementEventRecord, StorageError> {
    read.statement_event(id)?.ok_or_else(|| {
        StorageError::Corruption("committed statement import references a missing event".into())
    })
}

const fn disposition(value: &StatementDisposition) -> StatementEventDisposition {
    match value {
        StatementDisposition::Endpoint(_) => StatementEventDisposition::Endpoint,
        StatementDisposition::Trade(_) => StatementEventDisposition::Trade,
        StatementDisposition::Movement(_) => StatementEventDisposition::Movement,
        StatementDisposition::Onchain(_) => StatementEventDisposition::Onchain,
        StatementDisposition::LiquidChain(_) => StatementEventDisposition::LiquidChain,
        StatementDisposition::Review { .. } => StatementEventDisposition::Review,
        StatementDisposition::Unavailable { .. } => StatementEventDisposition::Unavailable,
    }
}
