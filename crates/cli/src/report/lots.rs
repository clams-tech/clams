#![doc = "Retained network selection for holdings reports."]

pub(super) mod json;

use crate::storage::CliResult;
use clams_engine::EngineRead;
use clams_storage_sqlite::api::journal::JournalReadLimits;

#[doc = r" Resolves an optional network selector against the generation's retained source contexts."]
pub(super) fn report_networks(
    read: &EngineRead<'_>,
    selected: Option<&str>,
) -> CliResult<Vec<String>> {
    let networks = read.report_networks(JournalReadLimits::default())?;
    match selected {
        Some(network) if networks.iter().any(|known| known == network) => {
            Ok(vec![network.to_owned()])
        }
        Some(network) => Err(format!(
            "source network {network} is not present in this journal generation; choose {} or omit --network", networks.join(", ")
        )
        .into()),
        None => Ok(networks),
    }
}
