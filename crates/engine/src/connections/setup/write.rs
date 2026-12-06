#![doc = "The add and configure entry points that save settings and credentials in one write."]

use clams_ledger::{ConnectionId, Revision};
use clams_storage_sqlite::ConnectionMaterialBinding;

use super::{ConnectionSetup, ConnectionSetupError, require_kind};
use crate::{
    Engine,
    connections::{
        ConnectionCredentials, ConnectionDescriptor, RegisterConnectionRequest,
        configuring::Configuring, credentials,
    },
};

impl Engine {
    #[doc = "Registers a connection, stores its settings and saves its credentials in one"]
    #[doc = "transaction, so a rejected input writes nothing: no connection and no label taken."]
    #[doc = ""]
    #[doc = "Settings validate exactly as configuring the kind does. Credentials are checked locally,"]
    #[doc = "as sync checks them before contacting the provider; nothing contacts a provider here."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects settings for another kind, credential files the kind does not use or that fail"]
    #[doc = "their local checks, and returns the registration and configure rejections of the kind."]
    pub fn add_connection(
        &mut self,
        request: &RegisterConnectionRequest,
        setup: &ConnectionSetup,
        credentials: &ConnectionCredentials,
    ) -> Result<Revision, ConnectionSetupError> {
        require_kind(setup, request.kind)?;
        let prepared = self.registration(request)?;
        self.write_setup(Configuring::New(&prepared), Some(setup), credentials, false)
    }

    #[doc = "Replaces a registered connection's settings, its saved credentials, or both, in one"]
    #[doc = "transaction."]
    #[doc = ""]
    #[doc = "Settings without credentials keep the saved credentials only when the settings are"]
    #[doc = "unchanged, as configuring the kind does. An authentication file replaces the whole saved"]
    #[doc = "set, clearing an omitted CA; a CA file alone keeps the saved authentication. Credentials"]
    #[doc = "without settings are checked against the saved settings and leave the root revision"]
    #[doc = "unchanged."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a missing connection, an empty request, credentials for an unconfigured"]
    #[doc = "connection, and the rejections of [`Self::add_connection`]."]
    pub fn configure_connection(
        &mut self,
        connection: ConnectionId,
        setup: Option<&ConnectionSetup>,
        credentials: &ConnectionCredentials,
    ) -> Result<Revision, ConnectionSetupError> {
        if setup.is_none() && credentials.is_empty() {
            return Err(ConnectionSetupError::NothingToConfigure);
        }
        self.write_setup(Configuring::Saved(connection), setup, credentials, false)
    }

    #[doc = "Validates replacing a registered connection's settings, saved credentials, or both without writing."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a missing connection, an empty request, credentials for an unconfigured"]
    #[doc = "connection, and the rejections of [`Self::configure_connection`]."]
    pub fn preview_connection_configuration(
        &mut self,
        connection: ConnectionId,
        setup: Option<&ConnectionSetup>,
        credentials: &ConnectionCredentials,
    ) -> Result<Revision, ConnectionSetupError> {
        if setup.is_none() && credentials.is_empty() {
            return Err(ConnectionSetupError::NothingToConfigure);
        }
        self.write_setup(Configuring::Saved(connection), setup, credentials, true)
    }

    fn write_setup(
        &mut self,
        target: Configuring<'_>,
        setup: Option<&ConnectionSetup>,
        supplied: &ConnectionCredentials,
        dry_run: bool,
    ) -> Result<Revision, ConnectionSetupError> {
        let read = self.read()?;
        let descriptor = target
            .descriptor(&read)?
            .ok_or(ConnectionSetupError::MissingConnection(target.id()))?;
        let kind = descriptor.connection.kind;
        credentials::require_accepted(supplied, kind)?;
        let saved = match target {
            Configuring::Saved(id) => read.view().connection_material(id)?,
            Configuring::New(_) => None,
        };
        let current_revision = read.root_info()?.data_revision;
        drop(read);
        let Some(setup) = setup else {
            return self.replace_credentials(&descriptor, saved, supplied, dry_run);
        };
        require_kind(setup, kind)?;
        let mut plan = self.plan_setup(target, setup)?;
        if !supplied.is_empty() {
            let base = plan.material.take();
            let mut material = credentials::merge(&binding(&descriptor)?, base, supplied);
            let settings = plan
                .settings()
                .ok_or(ConnectionSetupError::Unconfigured(target.id()))?;
            credentials::normalize_lnc_pairing(settings, &mut material)?;
            credentials::check(settings, &material)?;
            plan.material = Some(material);
        }
        if dry_run {
            return Ok(current_revision);
        }
        Ok(self.store_configuration(target, &plan)?)
    }

    fn replace_credentials(
        &mut self,
        descriptor: &ConnectionDescriptor,
        saved: Option<clams_storage_sqlite::ConnectionMaterial>,
        supplied: &ConnectionCredentials,
        dry_run: bool,
    ) -> Result<Revision, ConnectionSetupError> {
        let id = descriptor.connection.id;
        let settings = descriptor
            .configuration
            .as_ref()
            .and_then(|record| record.configuration.settings.as_ref())
            .ok_or(ConnectionSetupError::Unconfigured(id))?;
        let mut material = credentials::merge(&binding(descriptor)?, saved, supplied);
        credentials::normalize_lnc_pairing(settings, &mut material)?;
        credentials::check(settings, &material)?;
        if !dry_run {
            self.store
                .replace_connection_materials(std::slice::from_ref(&material))?;
        }
        Ok(self.read()?.root_info()?.data_revision)
    }
}

fn binding(
    descriptor: &ConnectionDescriptor,
) -> Result<ConnectionMaterialBinding, ConnectionSetupError> {
    let configuration = descriptor
        .configuration
        .as_ref()
        .ok_or(ConnectionSetupError::Unconfigured(descriptor.connection.id))?;
    Ok(ConnectionMaterialBinding {
        connection_id: descriptor.connection.id,
        generation: descriptor.connection.generation,
        configuration_revision: configuration.revision,
        source: None,
    })
}
