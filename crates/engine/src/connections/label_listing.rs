#![doc = "Label-ordered connection descriptor pages from one committed read view."]

use std::collections::BTreeMap;

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::{ConnectionCursor, ConnectionState, Page, PageLimit, StorageError};

use super::{ConnectionDescriptor, descriptor};
use crate::EngineRead;

impl EngineRead<'_> {
    #[doc = "Pages the descriptors of connections in `state` by case-sensitive label, with unlabelled connections first and connection IDs breaking ties."]
    #[doc = ""]
    #[doc = "Scans stored configurations while retaining only the requested rows and one connection-ID page."]
    #[doc = "Cursors identify the last returned connection in the same root revision."]
    #[doc = "# Errors"]
    #[doc = "Returns stale cursors, descriptor page overflow, inconsistent references or backend errors."]
    pub fn connection_descriptors_by_label(
        &self,
        state: ConnectionState,
        cursor: Option<&ConnectionCursor>,
        limit: PageLimit,
    ) -> Result<Page<ConnectionDescriptor, ConnectionCursor>, StorageError> {
        let after = after_key(self, cursor)?;
        let maximum = usize::try_from(limit.rows())
            .map_err(|error| StorageError::backend("converting connection page rows", error))?;
        let mut selected = BTreeMap::new();
        let mut by_id = None;
        let mut has_more = false;
        loop {
            let page = self.connections(by_id.as_ref(), PageLimit::default())?;
            for connection in page.items {
                if connection.state != state {
                    continue;
                }
                let configuration = self.connection_configuration(connection.id)?;
                let value = descriptor(connection, configuration)?;
                let key = label_key(&value);
                if after.as_ref().is_some_and(|after| &key <= after) {
                    continue;
                }
                selected.insert(key, value);
                if selected.len() > maximum {
                    selected.pop_last();
                    has_more = true;
                }
            }
            by_id = page.next;
            if by_id.is_none() {
                break;
            }
        }
        let root = self.root_info()?;
        let next = has_more
            .then(|| {
                selected
                    .last_key_value()
                    .map(|(_, value)| ConnectionCursor {
                        root_id: root.root_id,
                        data_revision: root.data_revision,
                        last_id: value.connection.id,
                    })
            })
            .flatten();
        let items = selected.into_values().collect::<Vec<_>>();
        Ok(Page { items, next })
    }
}

fn label_key(value: &ConnectionDescriptor) -> (Option<String>, ConnectionId) {
    (
        value
            .configuration
            .as_ref()
            .map(|record| record.configuration.label.clone()),
        value.connection.id,
    )
}

fn after_key(
    read: &EngineRead<'_>,
    cursor: Option<&ConnectionCursor>,
) -> Result<Option<(Option<String>, ConnectionId)>, StorageError> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    let root = read.root_info()?;
    if cursor.root_id != root.root_id || cursor.data_revision != root.data_revision {
        return Err(StorageError::stale_cursor("connection labels"));
    }
    let value = read
        .connection_descriptor(cursor.last_id)?
        .ok_or_else(|| StorageError::stale_cursor("connection labels"))?;
    Ok(Some(label_key(&value)))
}
