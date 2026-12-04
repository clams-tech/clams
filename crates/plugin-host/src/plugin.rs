#![doc = r" A loaded connector plugin: links only the HTTP import, and validates each call's output."]

mod authorization;
mod remap;

pub use remap::RemapBatch;

use std::time::Instant;

use clams_http::Tls;
use clams_journal::plugin::PluginId;
use clams_ledger::ConnectionId;
use wasmtime::component::{
    ComponentExportIndex, ComponentNamedList, Instance, Lift, Linker, Lower,
};
use wasmtime::{Engine, Store, StoreContextMut};

use crate::connection::UserEndpoint;
use crate::error::{PluginError, plugin_text};
use crate::fetch::{
    MAX_BATCH_REQUESTS, OriginFetcher, Refused, endpoint_fetcher, fetch, fetch_batch,
    origin_fetchers,
};
use crate::input::PageRequest;
use crate::limits::HostLimits;
use crate::manifest::{Manifest, PluginKind, World};
use crate::output::{CatalogueAsset, Page, Validation};
use crate::runner::{ImportRule, Runner, export_functions};
use crate::sandbox::{CallControl, CallState};
use crate::wit;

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
            |engine| link(engine, &http_interface),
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
        let (mapping_version, (output,)) =
            self.runner
                .run_with_endpoint(endpoint_fetcher, control, |store, instance| {
                    let version = self.version(store, instance)?;
                    let input = (request.lower(endpoint_str),);
                    let result: SyncPageResult =
                        self.call(store, instance, &self.exports.sync_page, input)?;
                    Ok((version, result))
                })?;
        let secrets = request.secrets();
        let output = output.map_err(|error| self.sync_error(error, &secrets))?;
        self.validation(connection, mapping_version, assets, &secrets)
            .page(output)
    }

    #[doc = r" The version of the plugin's mapping from provider records to activities."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound or the sandbox."]
    pub fn mapping_version(&self) -> Result<u32, PluginError> {
        self.run(|store, instance| self.version(store, instance))
    }

    fn run<T>(
        &self,
        calls: impl FnOnce(&mut Store<CallState>, &Instance) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        self.runner.run_with(&CallControl::default(), calls)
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

fn check_stop(store: &mut StoreContextMut<'_, CallState>) -> wasmtime::Result<()> {
    if store.data().is_cancelled() {
        store.data_mut().mark_cancelled();
        return Err(wasmtime::Error::msg("the plugin call was cancelled"));
    }
    if Instant::now() >= store.data().deadline() {
        store.data_mut().mark_wall_time();
        return Err(wasmtime::Error::msg("the plugin exceeded its wall time"));
    }
    Ok(())
}

fn link(engine: &Engine, http: &str) -> wasmtime::Result<Linker<CallState>> {
    let mut linker = Linker::new(engine);
    let mut instance = linker.instance(http)?;
    instance.func_wrap(
        "fetch",
        |mut store: StoreContextMut<'_, CallState>, (request,): (wit::Request,)| {
            check_stop(&mut store)?;
            let outcome = {
                let state = store.data();
                fetch(
                    state.fetchers(),
                    state.deadline(),
                    state.cancellation(),
                    request,
                )
            };
            check_stop(&mut store)?;
            match outcome {
                Ok(response) => Ok((response,)),
                Err(Refused(origin)) => {
                    store.data_mut().refuse_origin(origin);
                    Err(wasmtime::Error::msg(
                        "the plugin fetched an unapproved origin",
                    ))
                }
            }
        },
    )?;
    instance.func_wrap(
        "fetch-batch",
        |mut store: StoreContextMut<'_, CallState>, (requests,): (Vec<wit::Request>,)| {
            check_stop(&mut store)?;
            if requests.len() > MAX_BATCH_REQUESTS {
                return Err(wasmtime::Error::msg(format!(
                    "fetch-batch accepts at most {MAX_BATCH_REQUESTS} requests"
                )));
            }
            let outcome = {
                let state = store.data();
                fetch_batch(
                    state.fetchers(),
                    state.deadline(),
                    state.cancellation(),
                    requests,
                )
            };
            check_stop(&mut store)?;
            match outcome {
                Ok(responses) => Ok((responses,)),
                Err(Refused(origin)) => {
                    store.data_mut().refuse_origin(origin);
                    Err(wasmtime::Error::msg(
                        "the plugin fetched an unapproved origin",
                    ))
                }
            }
        },
    )?;
    Ok(linker)
}
