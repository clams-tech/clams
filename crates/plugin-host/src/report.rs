#![doc = r" A loaded report plugin: a component that imports nothing, rendering one tax year of gains into validated text files and a document."]

mod input;
mod output;
mod wit;

use clams_journal::plugin::PluginId;
use wasmtime::component::{ComponentExportIndex, Linker};

use crate::error::PluginError;
use crate::limits::HostLimits;
use crate::manifest::{Manifest, PluginKind, ReportRequirements, World};
use crate::runner::{ImportRule, Runner, export_functions};

pub use input::{ReportAcquisition, ReportConnection, ReportNetwork, ReportRequest, ReportRow};
pub use output::{
    MAX_FILE_NAME_BYTES, MAX_REPORT_FILE_BYTES, MAX_REPORT_FILES, REPORT_MEDIA_TYPES, ReportFile,
    ReportOutput,
};

type RenderResult = (Result<wit::ReportOutput, String>,);

#[doc = r" A `clams:report` plugin may import nothing at all."]
const REPORT_IMPORTS: ImportRule = ImportRule {
    allowed: &[],
    statement: "a report plugin may import nothing, so it cannot contact any host",
};

#[doc = r" A compiled report plugin with no imports, ready to render. Each render runs in a fresh instance."]
pub struct ReportPlugin {
    manifest: Manifest,
    requirements: ReportRequirements,
    runner: Runner,
    render: ComponentExportIndex,
}

impl ReportPlugin {
    #[doc = r" Compiles `wasm`, refusing it if it imports anything."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError::Kind`] for a manifest of another kind, [`PluginError::Load`] for"]
    #[doc = r" bytes that are not a component, [`PluginError::ForbiddenImports`] listing every import,"]
    #[doc = r" and [`PluginError::Interface`] when `clams:report/report@1.0.0` is not exported."]
    pub fn load(manifest: Manifest, wasm: &[u8], limits: HostLimits) -> Result<Self, PluginError> {
        let plugin = manifest.id().clone();
        let requirements = match (manifest.world(), manifest.report()) {
            (World::ReportV1, Some(requirements)) => requirements.clone(),
            (
                World::ReportV1 | World::ConnectorV1 | World::ConnectorV2 | World::CsvTemplateV1,
                _,
            ) => {
                return Err(PluginError::Kind {
                    plugin,
                    expected: PluginKind::Report,
                    found: manifest.kind(),
                });
            }
        };
        let (runner, component) = Runner::compile(
            &plugin,
            wasm,
            limits,
            &REPORT_IMPORTS,
            |engine| Ok(Linker::new(engine)),
            Vec::new().into(),
        )?;
        let [render] = export_functions(&component, wit::input::INTERFACE, ["render"])
            .map_err(|message| PluginError::Interface { plugin, message })?;
        Ok(Self {
            manifest,
            requirements,
            runner,
            render,
        })
    }

    #[doc = r" The manifest the plugin was loaded with."]
    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    #[doc = r" The report requirements of the plugin's manifest."]
    #[must_use]
    pub const fn requirements(&self) -> &ReportRequirements {
        &self.requirements
    }

    #[doc = r" Renders `request` once, labelling rows with the manifest's holding-period terms, and"]
    #[doc = r" validates the output."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound, traps, reports its own failure,"]
    #[doc = r" or returns output that breaks a rule of its world."]
    pub fn render(&self, request: &ReportRequest) -> Result<ReportOutput, PluginError> {
        let input = (request.lower(self.requirements.holding_periods()),);
        let (rendered,): RenderResult = self
            .runner
            .run(|store, instance| self.runner.call(store, instance, &self.render, input))?;
        let secrets: Vec<&[u8]> = request
            .license
            .iter()
            .flat_map(crate::license::License::secrets)
            .collect();
        let output = rendered.map_err(|message| self.runner.failed(&message, &secrets))?;
        output::validate(output).map_err(|reason| PluginError::InvalidOutput {
            plugin: self.plugin().clone(),
            provider: None,
            reason,
        })
    }

    const fn plugin(&self) -> &PluginId {
        self.runner.plugin()
    }
}
