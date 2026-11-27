#![doc = r" Adding and configuring plugin connections with their endpoint, CA and options in one write each."]

use std::path::Path;

use clams_journal::plugin::PluginId;
use clams_ledger::{ConnectionId, Generation, Revision};
use clams_plugin_host::{Manifest, PluginKind};
use clams_storage_sqlite::ConnectionMaterialBinding;
use clams_storage_sqlite::api::catalogue::{
    CatalogueChangeSet, CatalogueMutation, ConnectionConfiguration, ConnectionSettings,
};

use super::credential::plugin_material;
use super::settings::{PluginSetup, PluginSetupError, checked, endpoint_trust};
use crate::Engine;
use crate::connections::RegisterConnectionRequest;
use crate::plugins::{PluginStoreError, installed_plugin};

#[doc = r" The manifest of the connector `plugin` installed in `plugins`."]
fn connector(plugins: &Path, plugin: &PluginId) -> Result<Manifest, PluginStoreError> {
    let manifest = installed_plugin(plugins, plugin)?
        .ok_or_else(|| PluginStoreError::NotInstalled {
            plugin: plugin.clone(),
        })?
        .manifest()
        .clone();
    if manifest.kind() != PluginKind::Connector {
        return Err(PluginStoreError::NotConnector {
            plugin: plugin.clone(),
            kind: manifest.kind(),
        });
    }
    Ok(manifest)
}

impl Engine {
    #[doc = r" Registers a plugin connection that syncs through the connector `plugin` installed in"]
    #[doc = r" `plugins`, with the endpoint, CA and options of `setup`, in one write."]
    #[doc = r""]
    #[doc = r" The endpoint is required exactly when the manifest sets `user_endpoint = true`, a CA needs"]
    #[doc = r" an endpoint, and the options are checked against the manifest's `[[options]]`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginSetupError`] for an uninstalled plugin or one that is not a connector,"]
    #[doc = r" settings its manifest refuses, an unreadable CA, or the registration's rejections; nothing"]
    #[doc = r" is written on error."]
    pub fn add_plugin_connection(
        &mut self,
        request: &RegisterConnectionRequest,
        plugins: &Path,
        plugin: &PluginId,
        setup: &PluginSetup,
    ) -> Result<Revision, PluginSetupError> {
        let manifest = connector(plugins, plugin)?;
        let settings = checked(&manifest, setup)?;
        endpoint_trust(&settings, setup.ca.as_deref())?;
        let mut prepared = self.registration(request)?;
        if let Some(configuration) = prepared.configuration.as_mut() {
            configuration.settings = Some(ConnectionSettings::Plugin(settings));
        }
        let material = setup.ca.clone().map(|ca| {
            plugin_material(
                ConnectionMaterialBinding {
                    connection_id: request.connection_id,
                    generation: Generation(1),
                    configuration_revision: Revision(1),
                    source: None,
                },
                None,
                Some(ca),
            )
        });
        Ok(self
            .store
            .create_plugin_connection(&prepared, plugin, material.as_ref())?)
    }

    #[doc = r" Replaces the endpoint and options of the plugin connection `connection` with those of"]
    #[doc = r" `setup`, checked as [`Self::add_plugin_connection`] checks them, in one write."]
    #[doc = r""]
    #[doc = r" The saved credential is kept. A CA in `setup` replaces the saved one; without one the"]
    #[doc = r" saved CA is kept while the endpoint stays the same and cleared when it changes."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginSetupError`] for a missing, inactive or non-plugin connection, an"]
    #[doc = r" uninstalled plugin, settings its manifest refuses, or an unreadable CA; nothing is"]
    #[doc = r" written on error."]
    pub fn configure_plugin_connection(
        &mut self,
        connection: ConnectionId,
        plugins: &Path,
        setup: &PluginSetup,
    ) -> Result<Revision, PluginSetupError> {
        let saved = self.plugin_connection(connection)?;
        let manifest = connector(plugins, &saved.plugin)?;
        let settings = checked(&manifest, setup)?;
        let ca = match &setup.ca {
            Some(ca) => Some(ca.clone()),
            None if settings.endpoint == saved.settings.endpoint => saved.ca.clone(),
            None => None,
        };
        endpoint_trust(&settings, ca.as_deref())?;
        let material = (saved.credential.is_some() || ca.is_some())
            .then(|| plugin_material(saved.binding.clone(), saved.credential.clone(), ca));
        let changes = CatalogueChangeSet {
            changes: vec![CatalogueMutation::PutConnectionConfiguration {
                configuration: ConnectionConfiguration {
                    settings: Some(ConnectionSettings::Plugin(settings)),
                    ..saved.configuration
                },
            }],
        };
        Ok(self
            .store
            .configure_connection(None, &changes, material.as_ref())?)
    }

    #[doc = r" Partially updates a plugin connection's endpoint, options, or CA, preserving omitted"]
    #[doc = r" endpoint and options, and optionally previews without writing when `dry_run` is true."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginSetupError`] when validation fails; nothing is written on error or dry run."]
    pub fn update_plugin_connection(
        &mut self,
        connection: ConnectionId,
        plugins: &Path,
        setup: &PluginSetup,
        dry_run: bool,
    ) -> Result<Revision, PluginSetupError> {
        let saved = self.plugin_connection(connection)?;
        let manifest = connector(plugins, &saved.plugin)?;
        let merged = merged_plugin_setup(&saved.settings, setup);
        let settings = checked(&manifest, &merged)?;
        let ca = match &setup.ca {
            Some(ca) => Some(ca.clone()),
            None if settings.endpoint == saved.settings.endpoint => saved.ca.clone(),
            None => None,
        };
        endpoint_trust(&settings, ca.as_deref())?;
        if dry_run {
            return Ok(self.read()?.root_info()?.data_revision);
        }
        let material = (saved.credential.is_some() || ca.is_some())
            .then(|| plugin_material(saved.binding.clone(), saved.credential.clone(), ca));
        let changes = CatalogueChangeSet {
            changes: vec![CatalogueMutation::PutConnectionConfiguration {
                configuration: ConnectionConfiguration {
                    settings: Some(ConnectionSettings::Plugin(settings)),
                    ..saved.configuration
                },
            }],
        };
        Ok(self
            .store
            .configure_connection(None, &changes, material.as_ref())?)
    }
}

fn merged_plugin_setup(
    saved: &clams_storage_sqlite::api::catalogue::PluginConnectionConfiguration,
    patch: &PluginSetup,
) -> PluginSetup {
    let endpoint = patch.endpoint.clone().or_else(|| saved.endpoint.clone());
    let mut merged = saved.options.clone();
    let mut raw = Vec::new();
    for choice in &patch.options {
        if let Some((name, value)) = choice.split_once('=') {
            merged.insert(name.to_owned(), value.to_owned());
        } else {
            raw.push(choice.clone());
        }
    }
    let mut options: Vec<String> = merged
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    options.extend(raw);
    PluginSetup {
        endpoint,
        options,
        ca: patch.ca.clone(),
    }
}
