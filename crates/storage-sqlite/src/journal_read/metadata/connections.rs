#![doc = r" Connection-only generation metadata and its retained native source network."]

use super::{
    ConnectionConfigurationRecord, ConnectionId, JournalConnectionMetadata, SqliteJournalRead,
    StorageError, load_connection_catalogue_records,
};
use crate::api::RecordLifecycle;

impl SqliteJournalRead<'_> {
    #[doc = r" Reads only connection identities referenced by this generation, including deleted configurations."]
    #[doc = r" # Errors"]
    #[doc = r" Returns configured row limits, malformed retained configurations, or adapter failures."]
    pub fn report_connection_metadata(
        &self,
    ) -> Result<Vec<JournalConnectionMetadata>, StorageError> {
        let ids = self.referenced_connections(self.limits.max_rows)?;
        let records = load_connection_catalogue_records(&self.view.connection, &ids)?;
        rows(&self.view.connection, ids, records)
    }
}

pub(super) fn rows(
    connection: &rusqlite::Connection,
    ids: Vec<ConnectionId>,
    records: Vec<(ConnectionConfigurationRecord, bool)>,
) -> Result<Vec<JournalConnectionMetadata>, StorageError> {
    ids.into_iter()
        .zip(records)
        .map(|(id, (record, deleted))| {
            let reported = crate::archive::stored_network(connection, id)?;
            Ok(JournalConnectionMetadata {
                network: connection_network(record.configuration.settings.as_ref(), reported),
                id,
                label: record.configuration.label,
                lifecycle: if deleted {
                    RecordLifecycle::Deleted
                } else {
                    RecordLifecycle::Live
                },
            })
        })
        .collect()
}

#[doc = r" The network of a connection: from its settings, or the network its source reported, kept in"]
#[doc = r" `connections.network`: an NWC wallet's network label or a Liquid source's genesis hash."]
#[doc = r" An NWC or Liquid connection that has not synced has no network."]
pub(crate) fn connection_network(
    settings: Option<&crate::api::catalogue::ConnectionSettings>,
    reported: Option<String>,
) -> Option<String> {
    use crate::api::catalogue::ConnectionSettings;
    let Some(settings) = settings else {
        return reported;
    };
    Some(match settings {
        ConnectionSettings::Nwc(_) | ConnectionSettings::Custom(_) => reported?,
        ConnectionSettings::CoreLn(value) => value.network.to_string(),
        ConnectionSettings::Lnd(value) => value.network.to_string(),
        ConnectionSettings::Phoenixd(value) => value.network.to_string(),
        ConnectionSettings::LiquidDescriptor(_) => {
            crate::api::catalogue::liquid_network_name(&reported?)
        }
        ConnectionSettings::BitcoinAddress(value) => value.network.to_string(),
        ConnectionSettings::BitcoinXpub(value) => value.network.to_string(),
        ConnectionSettings::BitcoinDescriptor(value) => value.network.to_string(),
        ConnectionSettings::Plugin(_) => return None,
    })
}
