#![doc = r" Compiles a plugin component under the import rule of its world and runs each call in a fresh instance and store, bounded in wall time and memory."]

use std::time::Instant;

use clams_journal::plugin::PluginId;
use wasmtime::component::{
    Component, ComponentExportIndex, ComponentNamedList, Instance, InstancePre, Lift, Linker, Lower,
};
use wasmtime::{Engine, Store, UpdateDeadline};

use crate::error::{PluginError, plugin_text};
use crate::fetch::{Fetchers, OriginFetcher};
use crate::limits::{HostLimits, MAX_COMPONENT_BYTES};
use crate::sandbox::{CallControl, CallState, shared_engine};

#[doc = r" The imports a world allows and the sentence that states the rule in a refusal."]
pub(crate) struct ImportRule {
    pub(crate) allowed: &'static [&'static str],
    pub(crate) statement: &'static str,
}

#[doc = r" One compiled, linked component and the bounds every call into it runs under."]
pub(crate) struct Runner {
    plugin: PluginId,
    limits: HostLimits,
    engine: Engine,
    instance: InstancePre<CallState>,
    fetchers: Fetchers,
}

impl Runner {
    #[doc = r" Compiles `wasm`, refuses any import `rule` does not allow, and links it with `link`."]
    #[doc = r" Returns the runner and the component, for looking up its exports."]
    pub(crate) fn compile(
        plugin: &PluginId,
        wasm: &[u8],
        limits: HostLimits,
        rule: &ImportRule,
        link: impl FnOnce(&Engine) -> wasmtime::Result<Linker<CallState>>,
        fetchers: Fetchers,
    ) -> Result<(Self, Component), PluginError> {
        let load_error = |message: String| PluginError::Load {
            plugin: plugin.clone(),
            message,
        };
        if wasm.len() > MAX_COMPONENT_BYTES {
            return Err(load_error(format!(
                "the component is larger than {MAX_COMPONENT_BYTES} bytes"
            )));
        }
        let engine = shared_engine().map_err(load_error)?;
        let component =
            Component::from_binary(&engine, wasm).map_err(|error| load_error(error.to_string()))?;
        let imports: Vec<String> = component
            .component_type()
            .imports(&engine)
            .map(|import| import.0.to_owned())
            .filter(|name| !rule.allowed.contains(&name.as_str()))
            .collect();
        if !imports.is_empty() {
            return Err(PluginError::ForbiddenImports {
                plugin: plugin.clone(),
                imports,
                rule: rule.statement,
            });
        }
        let instance = link(&engine)
            .and_then(|linker| linker.instantiate_pre(&component))
            .map_err(|error| PluginError::Interface {
                plugin: plugin.clone(),
                message: error.to_string(),
            })?;
        Ok((
            Self {
                plugin: plugin.clone(),
                limits,
                engine,
                instance,
                fetchers,
            },
            component,
        ))
    }

    #[doc = r" The bounds every call runs under."]
    pub(crate) const fn limits(&self) -> &HostLimits {
        &self.limits
    }

    #[doc = r" Admits `endpoint` in every later call, in place of any earlier endpoint."]
    pub(crate) fn set_endpoint(&mut self, endpoint: Option<OriginFetcher>) {
        self.fetchers = self.fetchers.with_endpoint(endpoint);
    }

    #[doc = r" The plugin the runner runs."]
    pub(crate) const fn plugin(&self) -> &PluginId {
        &self.plugin
    }

    fn store(&self, control: &CallControl) -> Store<CallState> {
        let state = CallState::new(
            self.fetchers.clone(),
            self.limits.wall_time(),
            self.limits.memory_bytes(),
            control,
        );
        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| state);
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(|mut store| {
            if store.data().is_cancelled() {
                store.data_mut().mark_cancelled();
                return Err(wasmtime::Error::msg("the plugin call was cancelled"));
            }
            if Instant::now() >= store.data().deadline() {
                store.data_mut().mark_wall_time();
                return Err(wasmtime::Error::msg("the plugin exceeded its wall time"));
            }
            Ok(UpdateDeadline::Continue(1))
        });
        store
    }

    #[doc = r" Runs `calls` against a fresh instance in a fresh store, under the shared epoch deadline."]
    pub(crate) fn run<T>(
        &self,
        calls: impl FnOnce(&mut Store<CallState>, &Instance) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        self.run_with(&CallControl::default(), calls)
    }

    #[doc = r" Runs `calls` against a fresh instance in a fresh store, respecting `control`."]
    pub(crate) fn run_with<T>(
        &self,
        control: &CallControl,
        calls: impl FnOnce(&mut Store<CallState>, &Instance) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        let mut store = self.store(control);
        if store.data().is_cancelled() {
            return Err(PluginError::Cancelled {
                plugin: self.plugin.clone(),
            });
        }
        if Instant::now() >= store.data().deadline() {
            return Err(PluginError::WallTime {
                plugin: self.plugin.clone(),
                limit: self.limits.wall_time(),
            });
        }
        self.instance
            .instantiate(&mut store)
            .map_err(|error| self.stopped(&store, &error))
            .and_then(|instance| calls(&mut store, &instance))
    }

    #[doc = r" Calls `export` with `params` in `instance`."]
    pub(crate) fn call<Params, Results>(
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
                plugin: self.plugin.clone(),
                message: error.to_string(),
            })?;
        function
            .call(&mut *store, params)
            .map_err(|error| self.stopped(store, &error))
    }

    pub(crate) fn stopped(&self, store: &Store<CallState>, error: &wasmtime::Error) -> PluginError {
        store
            .data()
            .classify(&self.plugin, self.limits.wall_time(), error)
    }

    #[doc = r" The plugin's own reported failure, with `secrets`, the credential or license it was given,"]
    #[doc = r" redacted before the message is bounded."]
    pub(crate) fn failed(&self, message: &str, secrets: &[&[u8]]) -> PluginError {
        PluginError::Failed {
            plugin: self.plugin.clone(),
            message: plugin_text(message, secrets),
        }
    }
}

#[doc = r" Looks up `interface` and each of `functions` among the component's exports, in order."]
pub(crate) fn export_functions<const N: usize>(
    component: &Component,
    interface: &str,
    functions: [&str; N],
) -> Result<[ComponentExportIndex; N], String> {
    let interface_index = component
        .get_export_index(None, interface)
        .ok_or_else(|| format!("missing export {interface}"))?;
    let mut found = Vec::with_capacity(N);
    for name in functions {
        found.push(
            component
                .get_export_index(Some(&interface_index), name)
                .ok_or_else(|| format!("missing function {name}"))?,
        );
    }
    found.try_into().or(Err(format!(
        "{interface} exports an unexpected function count"
    )))
}
