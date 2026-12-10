#![doc = r" A loaded connector plugin: links only the HTTP import, and validates each call's output."]

mod authorization;
mod link;
mod remap;

pub use remap::RemapBatch;

use clams_http::Tls;
use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use wasmtime::Store;
use wasmtime::component::{ComponentExportIndex, ComponentNamedList, Instance, Lift, Lower};

use crate::connection::UserEndpoint;
use crate::error::{PluginError, plugin_text};
use crate::fetch::{OriginFetcher, endpoint_fetcher, origin_fetchers};
use crate::input::PageRequest;
use crate::limits::HostLimits;
use crate::manifest::{Manifest, PluginKind, World};
use crate::output::{CatalogueAsset, Page, Validation};
use crate::runner::{ImportRule, Runner, export_functions};
use crate::sandbox::{CallControl, CallState};
use crate::wit;
use link::link_http;

type SyncPageResult = (Result<wit::PageOutput, wit::SyncError>,);

#[doc = r" The connector interface's functions."]
struct Exports {
    sync_page: ComponentExportIndex,
    remap: ComponentExportIndex,
    mapping_version: ComponentExportIndex,
    begin_authorization: ComponentExportIndex,
    poll_authorization: ComponentExportIndex,
    validate_credential: ComponentExportIndex,
    revoke: ComponentExportIndex,
}

#[doc = r" A compiled, linked connector plugin, ready to call concurrently across `&self` calls."]
pub struct Plugin {
    manifest: Manifest,
    runner: Runner,
    exports: Exports,
}

impl Plugin {
    #[doc = r" Compiles `wasm` and links it against the HTTP import alone."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] for wrong kind, invalid component, forbidden imports or missing interface."]
    pub fn load(
        manifest: Manifest,
        wasm: &[u8],
        limits: HostLimits,
        tls: &Tls,
    ) -> Result<Self, PluginError> {
        let plugin = manifest.id().clone();
        if manifest.world() != World::ConnectorV1 {
            return Err(PluginError::Kind {
                plugin,
                expected: PluginKind::Connector,
                found: manifest.kind(),
            });
        }
        let fetchers = origin_fetchers(manifest.origins(), &limits, tls).map_err(|message| {
            PluginError::Load {
                plugin: plugin.clone(),
                message,
            }
        })?;
        let http_interface = wit::http_interface(manifest.interface_version());
        let connector_interface = wit::connector_interface(manifest.interface_version());
        let rule = ImportRule {
            allowed: Some(&http_interface),
            statement: "a connector plugin may import only its declared clams:connector/http interface",
        };
        let (runner, component) = Runner::compile(
            &plugin,
            wasm,
            limits,
            &rule,
            |engine| link_http(engine, &http_interface),
            fetchers,
        )?;
        let [
            sync_page,
            remap,
            mapping_version,
            begin_authorization,
            poll_authorization,
            validate_credential,
            revoke,
        ] = export_functions(
            &component,
            &connector_interface,
            [
                "sync-page",
                "remap",
                "mapping-version",
                "begin-authorization",
                "poll-authorization",
                "validate-credential",
                "revoke",
            ],
        )
        .map_err(|message| PluginError::Interface { plugin, message })?;
        Ok(Self {
            manifest,
            runner,
            exports: Exports {
                sync_page,
                remap,
                mapping_version,
                begin_authorization,
                poll_authorization,
                validate_credential,
                revoke,
            },
        })
    }

    #[doc = r" The manifest the plugin was loaded with."]
    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn endpoint_fetcher(
        &self,
        endpoint: Option<&UserEndpoint>,
    ) -> Result<Option<OriginFetcher>, PluginError> {
        match endpoint {
            None => Ok(None),
            Some(_) if !self.manifest.user_endpoint() => Err(PluginError::Load {
                plugin: self.plugin().clone(),
                message: "the manifest does not set user_endpoint = true, so the plugin reaches only its approved origins".to_owned(),
            }),
            Some(endpoint) => endpoint_fetcher(endpoint, self.runner.limits())
                .map(Some)
                .map_err(|message| PluginError::Load {
                    plugin: self.plugin().clone(),
                    message,
                }),
        }
    }

    #[doc = r" Runs one sync page and validates it into a checkpoint for `connection`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound or the sandbox, reports a sync error, or returns invalid output."]
    pub fn sync_page(
        &self,
        request: &PageRequest,
        endpoint: Option<&UserEndpoint>,
        connection: ConnectionId,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
    ) -> Result<Page, PluginError> {
        self.sync_page_with(
            request,
            endpoint,
            connection,
            assets,
            &CallControl::default(),
        )
    }

    #[doc = r" Like [`Self::sync_page`], respecting `control`'s cancellation token and deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::sync_page`] does, including [`PluginError::Cancelled`]."]
    pub fn sync_page_with(
        &self,
        request: &PageRequest,
        endpoint: Option<&UserEndpoint>,
        connection: ConnectionId,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
        control: &CallControl,
    ) -> Result<Page, PluginError> {
        let endpoint_fetcher = self.endpoint_fetcher(endpoint)?;
        let endpoint_str = endpoint.map(UserEndpoint::as_str);
        let static_secrets = request.secrets();
        let ((mapping_version, (output,)), secrets) = self.runner.run_with_endpoint(
            endpoint_fetcher,
            control,
            &static_secrets,
            |store, instance| {
                let version = self.version(store, instance)?;
                let input = (request.lower(endpoint_str),);
                let result: SyncPageResult =
                    self.call(store, instance, &self.exports.sync_page, input)?;
                Ok((version, result))
            },
        )?;
        let secret_slices = secret_slices(&secrets);
        let output = output.map_err(|error| self.sync_error(error, &secret_slices))?;
        self.validation(connection, mapping_version, assets, &secret_slices)
            .page(output)
    }

    #[doc = r" The version of the plugin's mapping from provider records to activities."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound or the sandbox."]
    pub fn mapping_version(&self) -> Result<u32, PluginError> {
        let (version, _secrets) =
            self.runner
                .run_with(&CallControl::default(), &[], |store, instance| {
                    self.version(store, instance)
                })?;
        Ok(version)
    }

    fn version(
        &self,
        store: &mut Store<CallState>,
        instance: &Instance,
    ) -> Result<u32, PluginError> {
        let (version,): (u32,) = self.call(store, instance, &self.exports.mapping_version, ())?;
        Ok(version)
    }

    fn call<Params, Results>(
        &self,
        store: &mut Store<CallState>,
        instance: &Instance,
        export: &ComponentExportIndex,
        params: Params,
    ) -> Result<Results, PluginError>
    where
        Params: ComponentNamedList + Lower,
        Results: ComponentNamedList + Lift,
    {
        self.runner.call(store, instance, export, params)
    }

    fn failed(&self, message: &str, secrets: &[&[u8]]) -> PluginError {
        self.runner.failed(message, secrets)
    }

    fn plugin_error(&self, error: wit::PluginError, secrets: &[&[u8]]) -> PluginError {
        let plugin = self.plugin().clone();
        match error {
            wit::PluginError::LicenseInvalid(message) => PluginError::LicenseInvalid {
                plugin,
                message: plugin_text(&message, secrets),
            },
            wit::PluginError::RateLimited(retry_after_secs) => PluginError::RateLimited {
                plugin,
                retry_after_secs,
            },
            wit::PluginError::Transient(message) => PluginError::Transient {
                plugin,
                message: plugin_text(&message, secrets),
            },
            wit::PluginError::Rejected(message) => PluginError::Rejected {
                plugin,
                message: plugin_text(&message, secrets),
            },
            wit::PluginError::Failed(message) => self.failed(&message, secrets),
        }
    }

    fn sync_error(&self, error: wit::SyncError, secrets: &[&[u8]]) -> PluginError {
        let plugin = self.plugin().clone();
        match error {
            wit::SyncError::ReauthorizationRequired(message) => {
                PluginError::ReauthorizationRequired {
                    plugin,
                    message: plugin_text(&message, secrets),
                }
            }
            wit::SyncError::LicenseInvalid(message) => PluginError::LicenseInvalid {
                plugin,
                message: plugin_text(&message, secrets),
            },
            wit::SyncError::RateLimited(retry_after_secs) => PluginError::RateLimited {
                plugin,
                retry_after_secs,
            },
            wit::SyncError::Transient(message) => PluginError::Transient {
                plugin,
                message: plugin_text(&message, secrets),
            },
            wit::SyncError::Failed(message) => self.failed(&message, secrets),
        }
    }

    fn validation<'a>(
        &'a self,
        connection: ConnectionId,
        mapping_version: u32,
        assets: &'a dyn Fn(&str) -> Option<CatalogueAsset>,
        secrets: &'a [&'a [u8]],
    ) -> Validation<'a> {
        Validation {
            plugin: self.plugin(),
            connection,
            mapping_version,
            assets,
            secrets,
        }
    }

    const fn plugin(&self) -> &PluginId {
        self.runner.plugin()
    }
}

pub(super) fn secret_slices(secrets: &[Vec<u8>]) -> Vec<&[u8]> {
    secrets.iter().map(Vec::as_slice).collect()
}
