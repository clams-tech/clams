#![doc = r" A loaded connector plugin: compiles the component, links only the HTTP import, and runs each call in a fresh bounded store."]

mod authorization;

use std::sync::Arc;

use clams_http::Tls;
use clams_journal::plugin::PluginId;
use clams_journal::transfer::managed_balance::ManagedBalanceActivity;
use clams_ledger::ConnectionId;
use wasmtime::component::{
    Component, ComponentExportIndex, ComponentNamedList, Instance, InstancePre, Lift, Linker, Lower,
};
use wasmtime::{Config, Engine, Store, StoreContextMut};

use crate::error::{PluginError, plugin_text};
use crate::fetch::{OriginFetcher, Refused, fetch, origin_fetchers};
use crate::input::PageRequest;
use crate::limits::{HostLimits, MAX_COMPONENT_BYTES};
use crate::manifest::Manifest;
use crate::output::{CatalogueAsset, Page, Validation};
use crate::sandbox::{CallState, arm_watchdog};
use crate::wit::{self, CONNECTOR_INTERFACE, HTTP_INTERFACE};

type SyncPageResult = (Result<wit::PageOutput, String>,);
type RemapResult = (Result<wit::Outcome, String>,);

#[doc = r" The connector interface's functions."]
struct Exports {
    sync_page: ComponentExportIndex,
    remap: ComponentExportIndex,
    mapping_version: ComponentExportIndex,
    begin_authorization: ComponentExportIndex,
    poll_authorization: ComponentExportIndex,
    revoke: ComponentExportIndex,
}

#[doc = r" A compiled, linked connector plugin, ready to call. Calls take `&mut self` so one runs at a time."]
pub struct Plugin {
    manifest: Manifest,
    limits: HostLimits,
    engine: Engine,
    instance: InstancePre<CallState>,
    exports: Exports,
    fetchers: Arc<[OriginFetcher]>,
}

impl Plugin {
    #[doc = r" Compiles `wasm` and links it against the HTTP import alone."]
    #[doc = r""]
    #[doc = r" `tls` is the trust for the manifest origins: the bundled public roots in production."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError::Load`] for bytes that are not a component or exceed"]
    #[doc = r" [`MAX_COMPONENT_BYTES`],"]
    #[doc = r" [`PluginError::ForbiddenImports`] listing every import other than"]
    #[doc = r" `clams:connector/http@1.0.0`, and [`PluginError::Interface`] when the connector"]
    #[doc = r" interface is missing or the HTTP import has other types."]
    pub fn load(
        manifest: Manifest,
        wasm: &[u8],
        limits: HostLimits,
        tls: &Tls,
    ) -> Result<Self, PluginError> {
        let plugin = manifest.id().clone();
        let load_error = |message: String| PluginError::Load {
            plugin: plugin.clone(),
            message,
        };
        if wasm.len() > MAX_COMPONENT_BYTES {
            return Err(load_error(format!(
                "the component is larger than {MAX_COMPONENT_BYTES} bytes"
            )));
        }
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(|error| load_error(error.to_string()))?;
        let component =
            Component::from_binary(&engine, wasm).map_err(|error| load_error(error.to_string()))?;
        let imports: Vec<String> = component
            .component_type()
            .imports(&engine)
            .map(|import| import.0.to_owned())
            .filter(|name| name != HTTP_INTERFACE)
            .collect();
        if !imports.is_empty() {
            return Err(PluginError::ForbiddenImports { plugin, imports });
        }
        let interface_error = |message: String| PluginError::Interface {
            plugin: plugin.clone(),
            message,
        };
        let instance = link(&engine)
            .and_then(|linker| linker.instantiate_pre(&component))
            .map_err(|error| interface_error(error.to_string()))?;
        let exports = exports(&component).map_err(interface_error)?;
        let fetchers = origin_fetchers(manifest.origins(), &limits, tls)
            .map_err(|error| load_error(error.to_string()))?;
        Ok(Self {
            manifest,
            limits,
            engine,
            instance,
            exports,
            fetchers: fetchers.into(),
        })
    }

    #[doc = r" The manifest the plugin was loaded with."]
    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    #[doc = r" Runs one sync page and validates it into a checkpoint for `connection`."]
    #[doc = r""]
    #[doc = r" The plugin receives only `request`. `connection` and `assets` stay on the host: they tag"]
    #[doc = r" and price the output. Activities name assets by catalogue code, resolved through `assets`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound or the sandbox, reports its own"]
    #[doc = r" failure, or returns output that is not a valid checkpoint."]
    pub fn sync_page(
        &mut self,
        request: &PageRequest,
        connection: ConnectionId,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
    ) -> Result<Page, PluginError> {
        let (mapping_version, (output,)): (u32, SyncPageResult) = self.run(|store, instance| {
            let version = self.version(store, instance)?;
            let input = (request.lower(),);
            let output = self.call(store, instance, &self.exports.sync_page, input)?;
            Ok((version, output))
        })?;
        let secret = request.credential.secret();
        let output = output.map_err(|message| self.failed(&message, secret))?;
        self.validation(connection, mapping_version, assets, secret)
            .page(output)
    }

    #[doc = r" Re-maps one stored provider record with the plugin's current mapping."]
    #[doc = r""]
    #[doc = r" Returns the record's activity, or `None` when the plugin archives it only or deletes it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError`] as [`Self::sync_page`] does."]
    pub fn remap(
        &mut self,
        provider_id: &str,
        record: &[u8],
        connection: ConnectionId,
        assets: &dyn Fn(&str) -> Option<CatalogueAsset>,
    ) -> Result<Option<ManagedBalanceActivity>, PluginError> {
        let (mapping_version, (outcome,)): (u32, RemapResult) = self.run(|store, instance| {
            let version = self.version(store, instance)?;
            let params = (provider_id.to_owned(), record.to_vec());
            let outcome = self.call(store, instance, &self.exports.remap, params)?;
            Ok((version, outcome))
        })?;
        let outcome = outcome.map_err(|message| self.failed(&message, &[]))?;
        self.validation(connection, mapping_version, assets, &[])
            .outcome(provider_id, outcome)
    }

    #[doc = r" The version of the plugin's mapping from provider records to activities."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound or the sandbox."]
    pub fn mapping_version(&mut self) -> Result<u32, PluginError> {
        self.run(|store, instance| self.version(store, instance))
    }

    fn store(&self) -> Store<CallState> {
        let state = CallState::new(
            Arc::clone(&self.fetchers),
            self.limits.wall_time(),
            self.limits.memory_bytes(),
        );
        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| state);
        store.set_epoch_deadline(1);
        store.epoch_deadline_trap();
        store
    }

    #[doc = r" Runs `calls` against a fresh instance in a fresh store, under the wall-time watchdog."]
    fn run<T>(
        &self,
        calls: impl FnOnce(&mut Store<CallState>, &Instance) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        let mut store = self.store();
        let disarm = arm_watchdog(&self.engine, self.limits.wall_time());
        let called = self
            .instantiate(&mut store)
            .and_then(|instance| calls(&mut store, &instance));
        drop(disarm);
        called
    }

    fn version(
        &self,
        store: &mut Store<CallState>,
        instance: &Instance,
    ) -> Result<u32, PluginError> {
        let (version,): (u32,) = self.call(store, instance, &self.exports.mapping_version, ())?;
        Ok(version)
    }

    fn instantiate(&self, store: &mut Store<CallState>) -> Result<Instance, PluginError> {
        self.instance
            .instantiate(&mut *store)
            .map_err(|error| self.stopped(store, &error))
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
        let function = instance
            .get_typed_func::<Params, Results>(&mut *store, export)
            .map_err(|error| PluginError::Interface {
                plugin: self.manifest.id().clone(),
                message: error.to_string(),
            })?;
        function
            .call(&mut *store, params)
            .map_err(|error| self.stopped(store, &error))
    }

    fn stopped(&self, store: &Store<CallState>, error: &wasmtime::Error) -> PluginError {
        store
            .data()
            .classify(self.manifest.id(), self.limits.wall_time(), error)
    }

    #[doc = r" The plugin's own failure `message`, with `secret`, the credential or key it was given, redacted."]
    fn failed(&self, message: &str, secret: &[u8]) -> PluginError {
        PluginError::Failed {
            plugin: self.manifest.id().clone(),
            message: plugin_text(message, secret),
        }
    }

    fn validation<'a>(
        &'a self,
        connection: ConnectionId,
        mapping_version: u32,
        assets: &'a dyn Fn(&str) -> Option<CatalogueAsset>,
        secret: &'a [u8],
    ) -> Validation<'a> {
        Validation {
            plugin: self.plugin(),
            connection,
            mapping_version,
            assets,
            secret,
        }
    }

    const fn plugin(&self) -> &PluginId {
        self.manifest.id()
    }
}

fn link(engine: &Engine) -> wasmtime::Result<Linker<CallState>> {
    let mut linker = Linker::new(engine);
    linker.instance(HTTP_INTERFACE)?.func_wrap(
        "fetch",
        |mut store: StoreContextMut<'_, CallState>, (request,): (wit::Request,)| {
            let state = store.data();
            match fetch(state.fetchers(), state.deadline(), request) {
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
    Ok(linker)
}

fn exports(component: &Component) -> Result<Exports, String> {
    let interface = component
        .get_export_index(None, CONNECTOR_INTERFACE)
        .ok_or_else(|| format!("missing export {CONNECTOR_INTERFACE}"))?;
    let function = |name: &str| {
        component
            .get_export_index(Some(&interface), name)
            .ok_or_else(|| format!("missing function {name}"))
    };
    Ok(Exports {
        sync_page: function("sync-page")?,
        remap: function("remap")?,
        mapping_version: function("mapping-version")?,
        begin_authorization: function("begin-authorization")?,
        poll_authorization: function("poll-authorization")?,
        revoke: function("revoke")?,
    })
}
