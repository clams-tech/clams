#![doc = "Commit gate: the hook consulted around storage commits to drive lost-acknowledgement paths."]

use std::fmt::Debug;
use std::io;
use std::sync::Arc;

#[doc = r" A storage commit whose acknowledgement or preceding step can be lost."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CommitStep {
    SqliteInitialization,
    JournalPublication,
}

#[doc = r" Consulted immediately before and after the engine's storage commits so the"]
#[doc = r" engine can be driven through lost-acknowledgement and interrupted-commit paths."]
pub(crate) trait CommitGate: Debug + Send + Sync {
    fn before(&self, step: CommitStep) -> io::Result<()>;
}

#[derive(Debug)]
struct Unobstructed;

impl CommitGate for Unobstructed {
    fn before(&self, _step: CommitStep) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn unobstructed() -> Arc<dyn CommitGate> {
    Arc::new(Unobstructed)
}
