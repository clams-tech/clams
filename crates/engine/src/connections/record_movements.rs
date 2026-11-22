#![doc = "Thin movements of the Lightning, NWC, Phoenixd and Liquid record tables, prepared per connection."]

use clams_storage_sqlite::RecordMovementSource;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

use crate::projection::dirty::{MovementRefresh, Scope};
use crate::{Engine, ProjectionError};

impl Engine {
    #[doc = "Brings the movements of every Lightning node, NWC, Phoenixd and Liquid connection up to date as"]
    #[doc = "the scope of the build requires: all of them, only those of rows stamped after the active"]
    #[doc = "generation, or none."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the catalogue or an archive table cannot be read, or the write fails."]
    pub(crate) fn prepare_record_movements(
        &mut self,
        build: &Scope,
    ) -> Result<(), ProjectionError> {
        if !matches!(build, Scope::Full) {
            return self.write_record_movements(build);
        }
        self.store
            .drop_movement_link_key_index()
            .map_err(ProjectionError::SourceStorage)?;
        self.write_record_movements(build)?;
        self.store
            .create_movement_link_key_index()
            .map_err(ProjectionError::SourceStorage)
    }

    fn write_record_movements(&mut self, build: &Scope) -> Result<(), ProjectionError> {
        let mut cursor = None;
        loop {
            let page = self
                .read()
                .and_then(|read| {
                    read.connection_descriptors(
                        cursor.as_ref(),
                        clams_storage_sqlite::api::PageLimit::default(),
                    )
                })
                .map_err(ProjectionError::SourceStorage)?;
            for descriptor in page.items {
                if descriptor.connection.state != clams_storage_sqlite::api::ConnectionState::Active
                {
                    continue;
                }
                let id = descriptor.connection.id;
                let Some(network) = self.movement_network(&descriptor)? else {
                    continue;
                };
                let source = match descriptor.connection.kind {
                    ConnectionKind::Lnd | ConnectionKind::CoreLn | ConnectionKind::Custom => {
                        RecordMovementSource::LightningNode { network: &network }
                    }
                    ConnectionKind::Nwc => RecordMovementSource::Nwc,
                    ConnectionKind::Phoenixd => RecordMovementSource::Phoenixd,
                    ConnectionKind::LiquidDescriptor => {
                        RecordMovementSource::Liquid { network: &network }
                    }
                    ConnectionKind::Descriptor
                    | ConnectionKind::XPub
                    | ConnectionKind::Address
                    | ConnectionKind::River
                    | ConnectionKind::Phoenix
                    | ConnectionKind::Plugin => continue,
                };
                let refresh = build.movement_refresh(id);
                if refresh == MovementRefresh::Skip {
                    continue;
                }
                let stamped_after = match refresh {
                    MovementRefresh::Stamped(revision) => Some(revision),
                    MovementRefresh::Full | MovementRefresh::Skip => None,
                };
                let overrides =
                    self.invoice_key_overrides(descriptor.connection.kind, id, stamped_after)?;
                self.store
                    .prepare_record_movements(
                        id,
                        source,
                        crate::projection::lightning_units::hash_keys(&overrides),
                        stamped_after,
                    )
                    .map_err(ProjectionError::SourceStorage)?;
            }
            cursor = page.next;
            if cursor.is_none() {
                return Ok(());
            }
        }
    }

    fn movement_network(
        &self,
        descriptor: &super::ConnectionDescriptor,
    ) -> Result<Option<String>, ProjectionError> {
        let id = descriptor.connection.id;
        let settings = descriptor
            .configuration
            .as_ref()
            .and_then(|record| record.configuration.settings.as_ref());
        let network = match settings {
            Some(ConnectionSettings::Lnd(settings)) => settings.network.to_string(),
            Some(ConnectionSettings::CoreLn(settings)) => settings.network.to_string(),
            Some(ConnectionSettings::LiquidDescriptor(_)) => {
                return self
                    .read()
                    .and_then(|read| read.view().liquid_genesis(id))
                    .map(|genesis| genesis.map(|value| value.to_string()))
                    .map_err(ProjectionError::SourceStorage);
            }
            _ if descriptor.connection.kind == ConnectionKind::Custom => {
                return super::lightning_csv::projection_network(&self.store, id)
                    .map(|network| network.map(|value| value.to_string()));
            }
            _ => String::new(),
        };
        Ok(Some(network))
    }

    fn invoice_key_overrides(
        &self,
        kind: ConnectionKind,
        id: clams_ledger::ConnectionId,
        stamped_after: Option<u64>,
    ) -> Result<Vec<clams_storage_sqlite::RecordKeyOverride>, ProjectionError> {
        match kind {
            ConnectionKind::Lnd | ConnectionKind::CoreLn => {
                crate::projection::lightning_units::invoice_key_overrides(
                    self,
                    id,
                    stamped_after.unwrap_or(0),
                )
            }
            ConnectionKind::Nwc
            | ConnectionKind::XPub
            | ConnectionKind::Descriptor
            | ConnectionKind::Address
            | ConnectionKind::Phoenix
            | ConnectionKind::Custom
            | ConnectionKind::River
            | ConnectionKind::LiquidDescriptor
            | ConnectionKind::Phoenixd
            | ConnectionKind::Plugin => Ok(Vec::new()),
        }
    }
}
