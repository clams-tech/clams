#![doc = r" Identity and script watching of connection configuration mutations."]

use super::{StorageError, invalid};
use crate::api::catalogue::{ConnectionConfiguration, WatchedSources, watches_bitcoin_scripts};

#[doc = r" Validates a configuration mutation and returns its catalogue identity."]
#[doc = r""]
#[doc = r" Bitcoin wallet and address settings travel only with their watched sources, and"]
#[doc = r" watched sources only with such settings."]
pub(super) fn configuration_identity(
    configuration: &ConnectionConfiguration,
    watched: Option<&WatchedSources>,
) -> Result<(String, Option<String>), StorageError> {
    configuration.validate()?;
    if let Some(watched) = watched {
        watched.validate()?;
    }
    if watched.is_some() != watches_scripts(configuration) {
        return Err(invalid(
            "Bitcoin wallet and address settings travel with exactly their watched sources",
        ));
    }
    Ok((format!("config:{}", configuration.connection_id), None))
}

fn watches_scripts(configuration: &ConnectionConfiguration) -> bool {
    configuration
        .settings
        .as_ref()
        .is_some_and(watches_bitcoin_scripts)
}
