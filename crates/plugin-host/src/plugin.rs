#![doc = r" A loaded connector plugin: links only the HTTP import, and validates each call's output."]

mod authorization;

use clams_http::Tls;
use clams_journal::plugin::{PluginId, PluginOutcome};
use clams_ledger::ConnectionId;
use wasmtime::component::{
    ComponentExportIndex, ComponentNamedList, Instance, Lift, Linker, Lower,
};
use wasmtime::{Engine, Store, StoreContextMut};

use crate::error::PluginError;
use crate::fetch::{Refused, fetch, origin_fetchers};
use crate::input::PageRequest;
use crate::limits::HostLimits;
use crate::manifest::{Manifest, PluginKind, World};
use crate::output::{CatalogueAsset, Page, Validation};
use crate::runner::{ImportRule, Runner, export_functions};
use crate::sandbox::CallState;
use crate::wit::{
    self, CONNECTOR_INTERFACE, CONNECTOR_INTERFACE_V2, HTTP_INTERFACE, HTTP_INTERFACE_V2,
};

type SyncPageResult = (Result<wit::PageOutput, String>,);
type RemapResult = (Result<wit::Outcome, String>,);

#[doc = r" The only import a `clams:connector@1.x` plugin may have."]
const CONNECTOR_IMPORTS: ImportRule = ImportRule {
    allowed: &[HTTP_INTERFACE],
    statement: "a connector plugin may import only clams:connector/http@1.0.0",
};

#[doc = r" The only import a `clams:connector@2.x` plugin may have."]
const CONNECTOR_IMPORTS_V2: ImportRule = ImportRule {
    allowed: &[HTTP_INTERFACE_V2],
    statement: "a connector v2 plugin may import only clams:connector/http@2.0.0",
};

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
    runner: Runner,
    exports: Exports,
}

impl Plugin {
    #[doc = r" Compiles `wasm` and links it against the HTTP import alone."]
    #[doc = r""]
    #[doc = r" `tls` is the trust for the manifest origins: the bundled public roots in production."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError::Kind`] for a manifest of another kind, [`PluginError::Load`] for"]
    #[doc = r" bytes that are not a component or exceed [`crate::MAX_COMPONENT_BYTES`],"]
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
        let (imports, http, interface) = match manifest.world() {
            World::ConnectorV1 => (&CONNECTOR_IMPORTS, HTTP_INTERFACE, CONNECTOR_INTERFACE),
            World::ConnectorV2 => (
                &CONNECTOR_IMPORTS_V2,
                HTTP_INTERFACE_V2,
                CONNECTOR_INTERFACE_V2,
            ),
            World::ReportV1 | World::CsvTemplateV1 => {
                return Err(PluginError::Kind {
                    plugin,
                    expected: PluginKind::Connector,
                    found: manifest.kind(),
                });
            }
        };
        let fetchers = origin_fetchers(manifest.origins(), &limits, tls).map_err(|error| {
            PluginError::Load {
                plugin: plugin.clone(),
                message: error.to_string(),
            }
        })?;
        let (runner, component) = Runner::compile(
            &plugin,
            wasm,
            limits,
            imports,
            |engine| link(engine, http),
            fetchers.into(),
        )?;
        let [
            sync_page,
            remap,
            mapping_version,
            begin_authorization,
            poll_authorization,
            revoke,
        ] = export_functions(
            &component,
            interface,
            [
                "sync-page",
                "remap",
                "mapping-version",
                "begin-authorization",
                "poll-authorization",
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
                revoke,
            },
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
        let (mapping_version, (output,)) = self.run(|store, instance| {
            let version = self.version(store, instance)?;
            let input = (request.lower(),);
            let export = &self.exports.sync_page;
            let result = if self.manifest.world() == World::ConnectorV2 {
                self.call::<_, (Result<wit::PageOutputV2, String>,)>(
                    store, instance, export, input,
                )?
            } else {
                let (page,): SyncPageResult = self.call(store, instance, export, input)?;
                (page.map(Into::into),)
            };
            Ok((version, result))
        })?;
        let secrets = request.secrets();
        let output = output.map_err(|message| self.failed(&message, &secrets))?;
        self.validation(connection, mapping_version, assets, &secrets)
            .page(output)
    }

    #[doc = r" Re-maps one stored provider record with the plugin's current mapping."]
    #[doc = r""]
    #[doc = r" Returns the record's current accounting outcome."]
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
    ) -> Result<PluginOutcome, PluginError> {
        let (mapping_version, (outcome,)) = self.run(|store, instance| {
            let version = self.version(store, instance)?;
            let params = (provider_id.to_owned(), record.to_vec());
            let export = &self.exports.remap;
            let result = if self.manifest.world() == World::ConnectorV2 {
                self.call::<_, (Result<wit::OutcomeV2, String>,)>(store, instance, export, params)?
            } else {
                let (outcome,): RemapResult = self.call(store, instance, export, params)?;
                (outcome.map(Into::into),)
            };
            Ok((version, result))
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

    fn run<T>(
        &self,
        calls: impl FnOnce(&mut Store<CallState>, &Instance) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        self.runner.run(calls)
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

    #[doc = r" The plugin's own failure `message`, with `secrets`, the credential or license it was given,"]
    #[doc = r" redacted."]
    fn failed(&self, message: &str, secrets: &[&[u8]]) -> PluginError {
        self.runner.failed(message, secrets)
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

fn link(engine: &Engine, http: &str) -> wasmtime::Result<Linker<CallState>> {
    let mut linker = Linker::new(engine);
    linker.instance(http)?.func_wrap(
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
