#![doc = "Injected external dependencies of the engine's durability: commit gate, durable filesystem operations and fault injection."]

mod commit_gate;
mod durable_fs;

use std::sync::Arc;

pub(crate) use commit_gate::{CommitGate, CommitStep};
pub(crate) use durable_fs::DurableFs;

#[doc = r" Explicit external dependencies of the engine's durability and storage"]
#[doc = r" boundaries. The defaults are the real operating-system and storage behavior."]
#[derive(Clone, Debug)]
pub(crate) struct Seams {
    pub(crate) fs: DurableFs,
    pub(crate) gate: Arc<dyn CommitGate>,
}

impl Default for Seams {
    fn default() -> Self {
        Self {
            fs: DurableFs::os(),
            gate: commit_gate::unobstructed(),
        }
    }
}
