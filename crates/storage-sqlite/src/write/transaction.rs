#![doc = r" Write scopes: an own immediate transaction, or the process transaction already open on the connection."]

use super::{
    Connection, Revision, StorageError, Transaction, TransactionBehavior, map_sql_error, params,
};

#[doc = "A write unit that is its own immediate transaction, or part of the process transaction already open on the"]
#[doc = "connection, whose rollback undoes it with the rest of the build."]
pub(crate) enum WriteScope<'a> {
    Own(Transaction<'a>),
    Joined(&'a Connection),
}

impl<'a> From<Transaction<'a>> for WriteScope<'a> {
    fn from(transaction: Transaction<'a>) -> Self {
        Self::Own(transaction)
    }
}

impl std::ops::Deref for WriteScope<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        match self {
            Self::Own(transaction) => transaction,
            Self::Joined(connection) => connection,
        }
    }
}

impl WriteScope<'_> {
    #[doc = "Commits the transaction; a write joined to the process transaction commits with it."]
    pub(crate) fn commit(self) -> rusqlite::Result<()> {
        match self {
            Self::Own(transaction) => transaction.commit(),
            Self::Joined(_) => Ok(()),
        }
    }
}

#[doc = "Begins a write unit: an immediate transaction, or a join of the open process transaction. A savepoint per"]
#[doc = "unit would copy every page the unit touches to the sub-journal, and a failed unit fails the whole build."]
pub(crate) fn begin_scoped<'a>(
    connection: &'a mut Connection,
    operation: &'static str,
) -> Result<WriteScope<'a>, StorageError> {
    if connection.is_autocommit() {
        return begin_write(connection, operation).map(WriteScope::Own);
    }
    Ok(WriteScope::Joined(connection))
}

pub(crate) fn begin_write<'a>(
    connection: &'a mut Connection,
    operation: &'static str,
) -> Result<Transaction<'a>, StorageError> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| map_sql_error(operation, error))?;
    Ok(transaction)
}

#[doc = "Commits a write transaction inside a typed `sqlite_commit` diagnostic span."]
#[doc = "Debug-assertion builds record the outcome class and `work_items`; release builds commit directly."]
#[cfg(debug_assertions)]
pub(crate) fn commit_traced<'a>(
    transaction: impl Into<WriteScope<'a>>,
    work_items: usize,
) -> rusqlite::Result<()> {
    let span = tracing::info_span!(
        target: "clams::diagnostics",
        "clams_operation",
        operation = "sqlite_commit",
        stage = "commit",
        outcome_class = tracing::field::Empty,
        work_items = work_items,
    );
    let scope = transaction.into();
    let result = span.in_scope(|| scope.commit());
    span.record(
        "outcome_class",
        if result.is_ok() {
            "succeeded"
        } else {
            "failed"
        },
    );
    result
}

#[doc = "Commits a write transaction; release builds compile diagnostic spans out."]
#[cfg(not(debug_assertions))]
pub(crate) fn commit_traced<'a>(
    transaction: impl Into<WriteScope<'a>>,
    _work_items: usize,
) -> rusqlite::Result<()> {
    transaction.into().commit()
}

pub(crate) fn bump_revision(transaction: &Transaction<'_>) -> Result<Revision, StorageError> {
    let current: u64 = transaction
        .query_row(
            "SELECT data_revision FROM root_state WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("reading root revision", error))?;
    let next = checked_next(current, "root data revision")?;
    transaction
        .execute(
            "UPDATE root_state SET data_revision = ?1 WHERE singleton = 1",
            params![to_sql_u64(next, "root data revision")?],
        )
        .map_err(|error| map_sql_error("advancing root revision", error))?;
    Ok(Revision(next))
}

pub(crate) fn bump_chart_revision(transaction: &Transaction<'_>) -> Result<(), StorageError> {
    transaction
        .execute(
            "UPDATE root_state SET chart_revision = chart_revision + 1 WHERE singleton = 1",
            [],
        )
        .map_err(|error| map_sql_error("advancing chart revision", error))?;
    Ok(())
}

#[doc = "Advances the data revision, then commits or rolls back a dry run."]
pub(super) fn finish_data_write(
    transaction: Transaction<'_>,
    dry_run: bool,
    operation: &'static str,
) -> Result<(), StorageError> {
    bump_revision(&transaction)?;
    finish_write(transaction, dry_run, operation)
}

#[doc = "Advances both data and journal metadata revisions, finishes the transaction, and returns the data revision."]
pub(super) fn finish_journal_metadata_write(
    transaction: Transaction<'_>,
    dry_run: bool,
    operation: &'static str,
) -> Result<Revision, StorageError> {
    let revision = bump_revision(&transaction)?;
    let current: u64 = transaction
        .query_row(
            "SELECT journal_metadata_revision FROM root_state WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("reading event metadata revision", error))?;
    let next = checked_next(current, "event metadata revision")?;
    transaction
        .execute(
            "UPDATE root_state SET journal_metadata_revision = ?1 WHERE singleton = 1",
            params![to_sql_u64(next, "event metadata revision")?],
        )
        .map_err(|error| map_sql_error("advancing event metadata revision", error))?;
    finish_write(transaction, dry_run, operation)?;
    Ok(revision)
}

fn finish_write(
    transaction: Transaction<'_>,
    dry_run: bool,
    operation: &'static str,
) -> Result<(), StorageError> {
    if dry_run {
        transaction.rollback()
    } else {
        transaction.commit()
    }
    .map_err(|error| map_sql_error(operation, error))
}

pub(crate) fn checked_next(current: u64, resource: &'static str) -> Result<u64, StorageError> {
    current
        .checked_add(1)
        .filter(|next| i64::try_from(*next).is_ok())
        .ok_or_else(|| StorageError::LimitExceeded {
            resource,
            maximum: i64::MAX.unsigned_abs(),
            actual: current.saturating_add(1),
        })
}

pub(crate) fn to_sql_u64(value: u64, resource: &'static str) -> Result<i64, StorageError> {
    let maximum = i64::MAX.unsigned_abs();
    if value > maximum {
        return Err(StorageError::LimitExceeded {
            resource,
            maximum,
            actual: value,
        });
    }
    i64::try_from(value).map_err(StorageError::invalid_because(
        "value is not representable as a SQLite integer",
    ))
}
