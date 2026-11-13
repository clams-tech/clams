#![doc = r" One idle read connection kept warm between read views."]

use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::api::StorageError;
use rusqlite::Connection;

#[doc = "One idle read connection kept warm between read views so each view skips reparsing the schema."]
#[derive(Default)]
pub(crate) struct ReaderPool {
    idle: Mutex<Option<Connection>>,
}

impl ReaderPool {
    #[doc = "Takes the idle connection when it is outside any transaction."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a backend error when the pool lock is poisoned. The lock stays poisoned."]
    pub(crate) fn take(&self) -> Result<Option<Connection>, StorageError> {
        let mut idle = lock_idle(&self.idle)?;
        Ok(idle.take().filter(Connection::is_autocommit))
    }

    #[doc = "Keeps a connection whose read transaction has already ended."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a backend error when the pool lock is poisoned. The supplied connection is dropped."]
    pub(crate) fn put(&self, connection: Connection) -> Result<(), StorageError> {
        let mut idle = lock_idle(&self.idle)?;
        *idle = Some(connection);
        Ok(())
    }
}

fn lock_idle(
    idle: &Mutex<Option<Connection>>,
) -> Result<MutexGuard<'_, Option<Connection>>, StorageError> {
    match idle.lock() {
        Ok(guard) => Ok(guard),
        Err(poisoned) => Err(poisoned_pool(poisoned)),
    }
}

fn poisoned_pool(poisoned: PoisonError<MutexGuard<'_, Option<Connection>>>) -> StorageError {
    drop(poisoned);
    StorageError::Backend {
        operation: "reusing a read connection",
        source: Box::new(PoisonedReadConnection),
    }
}

#[derive(Debug)]
struct PoisonedReadConnection;

impl fmt::Display for PoisonedReadConnection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("read connection lock is poisoned")
    }
}

impl std::error::Error for PoisonedReadConnection {}

