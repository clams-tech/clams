#![doc = r" Which connections of a book sync through an installed plugin."]

use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, PageLimit, StorageError};

use crate::EngineRead;

impl EngineRead<'_> {
    #[doc = r" Every active connection of this book that syncs through `plugin`, in identity order; a"]
    #[doc = r" deleted connection no longer syncs and is not counted."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the connections cannot be read."]
    pub fn plugin_connections(&self, plugin: &PluginId) -> Result<Vec<ConnectionId>, StorageError> {
        let mut connections = Vec::new();
        let mut cursor = None;
        loop {
            let page = self.connection_descriptors(cursor.as_ref(), PageLimit::default())?;
            for descriptor in &page.items {
                let id = descriptor.connection.id;
                if descriptor.connection.kind == ConnectionKind::Plugin
                    && descriptor.connection.state == ConnectionState::Active
                    && self.view().connection_plugin(id)?.as_ref() == Some(plugin)
                {
                    connections.push(id);
                }
            }
            cursor = page.next;
            if cursor.is_none() {
                connections.sort_unstable();
                return Ok(connections);
            }
        }
    }
}
