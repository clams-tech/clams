#![doc = r" A loaded report plugin: a component that imports nothing, rendering one tax year of accounting data into validated text files and a document, either one-shot or streamed in bounded chunks."]

mod input;
mod output;
mod wit;

use clams_journal::plugin::PluginId;
use wasmtime::component::{ComponentExportIndex, Instance, Linker};

use crate::error::PluginError;
use crate::fetch::Fetchers;
use crate::limits::HostLimits;
use crate::manifest::{Manifest, PluginKind, ReportRequirements, World};
use crate::runner::{ImportRule, Runner, export_functions};
use crate::sandbox::CallState;

pub use input::{
    ReportAcquisition, ReportBalanceSheet, ReportBalanceSheetRow, ReportConnection,
    ReportConnectionHolding, ReportHoldingLot, ReportHoldings, ReportJournalRow,
    ReportLightningPnl, ReportNetwork, ReportRequest, ReportRow, ReportUnusedDesignation,
};
pub use output::{
    MAX_FILE_NAME_BYTES, MAX_REPORT_FILE_BYTES, MAX_REPORT_FILES, REPORT_MEDIA_TYPES, ReportFile,
    ReportOutput,
};

type RenderResult = (Result<wit::ReportOutput, String>,);
type UnitResult = (Result<(), String>,);

#[doc = r" Maximum gain or journal rows pushed per call to a streaming report plugin."]
const STREAM_CHUNK_ROWS: usize = 4_096;

#[doc = r" A `clams:report` plugin may import nothing at all."]
const REPORT_IMPORTS: ImportRule = ImportRule {
    allowed: &[],
    statement: "a report plugin may import nothing, so it cannot contact any host",
};

struct StreamingExports {
    begin_report: ComponentExportIndex,
    begin_network: ComponentExportIndex,
    push_gain_rows: ComponentExportIndex,
    push_journal_rows: ComponentExportIndex,
    finish_report: ComponentExportIndex,
}

enum ReportExports {
    OneShot(ComponentExportIndex),
    Streaming(StreamingExports),
}

#[doc = r" A compiled report plugin with no imports, ready to render. Each render runs in a fresh instance."]
pub struct ReportPlugin {
    manifest: Manifest,
    requirements: ReportRequirements,
    runner: Runner,
    exports: ReportExports,
}

impl ReportPlugin {
    #[doc = r" Compiles `wasm`, refusing it if it imports anything."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError::Kind`] for a manifest of another kind, [`PluginError::Load`] for"]
    #[doc = r" bytes that are not a component, [`PluginError::ForbiddenImports`] listing every import,"]
    #[doc = r" and [`PluginError::Interface`] when neither `clams:report/report@1.0.0` nor"]
    #[doc = r" `clams:report/streaming@1.0.0` is exported."]
    pub fn load(manifest: Manifest, wasm: &[u8], limits: HostLimits) -> Result<Self, PluginError> {
        let plugin = manifest.id().clone();
        let requirements = match (manifest.world(), manifest.report()) {
            (World::ReportV1, Some(requirements)) => requirements.clone(),
            (World::ReportV1 | World::ConnectorV1 | World::CsvTemplateV1, _) => {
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
            Fetchers::none(),
        )?;
        let exports = if component
            .get_export_index(None, wit::streaming::INTERFACE)
            .is_some()
        {
            let [
                begin_report,
                begin_network,
                push_gain_rows,
                push_journal_rows,
                finish_report,
            ] = export_functions(
                &component,
                wit::streaming::INTERFACE,
                [
                    "begin-report",
                    "begin-network",
                    "push-gain-rows",
                    "push-journal-rows",
                    "finish-report",
                ],
            )
            .map_err(|message| PluginError::Interface { plugin, message })?;
            ReportExports::Streaming(StreamingExports {
                begin_report,
                begin_network,
                push_gain_rows,
                push_journal_rows,
                finish_report,
            })
        } else {
            let [render] = export_functions(&component, wit::input::INTERFACE, ["render"])
                .map_err(|message| PluginError::Interface { plugin, message })?;
            ReportExports::OneShot(render)
        };
        Ok(Self {
            manifest,
            requirements,
            runner,
            exports,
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
    #[doc = r" validates the output. Streaming components receive gain and journal rows in bounded"]
    #[doc = r" chunks inside one WebAssembly instance."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound, traps, reports its own failure,"]
    #[doc = r" or returns output that breaks a rule of its world."]
    pub fn render(&self, request: &ReportRequest) -> Result<ReportOutput, PluginError> {
        let secrets: Vec<&[u8]> = request
            .license
            .iter()
            .flat_map(crate::license::License::secrets)
            .collect();
        let output = match &self.exports {
            ReportExports::OneShot(render) => {
                let input = (request.lower(self.requirements.holding_periods()),);
                let (rendered,): RenderResult = self
                    .runner
                    .run(|store, instance| self.runner.call(store, instance, render, input))?;
                rendered.map_err(|message| self.runner.failed(&message, &secrets))?
            }
            ReportExports::Streaming(streaming) => self.runner.run(|store, instance| {
                self.run_streaming(store, instance, streaming, request, &secrets)
            })?,
        };
        output::validate(output).map_err(|reason| PluginError::InvalidOutput {
            plugin: self.plugin().clone(),
            provider: None,
            reason,
        })
    }

    fn run_streaming(
        &self,
        store: &mut wasmtime::Store<CallState>,
        instance: &Instance,
        streaming: &StreamingExports,
        request: &ReportRequest,
        secrets: &[&[u8]],
    ) -> Result<wit::ReportOutput, PluginError> {
        let periods = self.requirements.holding_periods();
        let zone = request.tax_year.zone();
        let header = (request.lower_header(periods),);
        let (started,): UnitResult =
            self.runner
                .call(store, instance, &streaming.begin_report, header)?;
        started.map_err(|message| self.runner.failed(&message, secrets))?;
        for network in &request.networks {
            let summary = (input::lower_network_summary(network),);
            let (begun,): UnitResult =
                self.runner
                    .call(store, instance, &streaming.begin_network, summary)?;
            begun.map_err(|message| self.runner.failed(&message, secrets))?;
            for chunk in network.rows.chunks(STREAM_CHUNK_ROWS) {
                let rows: Vec<wit::input::GainRow> = chunk
                    .iter()
                    .map(|row| input::lower_row(row, periods, zone))
                    .collect();
                let (pushed,): UnitResult =
                    self.runner
                        .call(store, instance, &streaming.push_gain_rows, (rows,))?;
                pushed.map_err(|message| self.runner.failed(&message, secrets))?;
            }
        }
        if let Some(entries) = request.journal_entries.as_deref() {
            for chunk in entries.chunks(STREAM_CHUNK_ROWS) {
                let rows = input::lower_journal_chunk(chunk, zone);
                let (pushed,): UnitResult =
                    self.runner
                        .call(store, instance, &streaming.push_journal_rows, (rows,))?;
                pushed.map_err(|message| self.runner.failed(&message, secrets))?;
            }
        }
        let (rendered,): RenderResult =
            self.runner
                .call(store, instance, &streaming.finish_report, ())?;
        rendered.map_err(|message| self.runner.failed(&message, secrets))
    }

    const fn plugin(&self) -> &PluginId {
        self.runner.plugin()
    }
}
