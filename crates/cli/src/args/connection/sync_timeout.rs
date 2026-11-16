#![doc = r" The sync timeout argument."]

use clams_engine::{CancellationToken, connections::SyncExecution};
use std::time::{Duration, Instant};

use crate::storage::CliResult;

#[derive(clap::Args, Clone, Copy)]
pub(crate) struct SyncTimeout {
    #[doc = r" Positive wall-time bound for this invocation in seconds; a sync stopped by it keeps its committed checkpoints and resumes on the next run."]
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout_seconds: u64,
}

impl SyncTimeout {
    #[doc = r" Creates the invocation's deadline before the owning workflow selects sources."]
    pub(crate) fn fresh_execution(
        self,
        cancellation: &CancellationToken,
    ) -> CliResult<SyncExecution<'_>> {
        let deadline = Instant::now()
            .checked_add(Duration::from_secs(self.timeout_seconds))
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "--timeout-seconds exceeds the representable invocation deadline",
                )
            })?;
        Ok(SyncExecution::new(deadline, cancellation).with_plugins(
            clams_engine::plugins::InstalledPlugins::new(crate::args::plugins_dir()),
        ))
    }
}
