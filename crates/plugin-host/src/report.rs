#![doc = r" A loaded report plugin: a component that imports nothing, rendering one tax year of accounting data into validated text files and a document, either one-shot or streamed in bounded chunks."]

mod input;
mod output;
mod wit;

use clams_journal::plugin::PluginId;
use clams_ledger::Zone;
use wasmtime::component::{ComponentExportIndex, Instance, Linker};

use crate::error::{PluginError, redacted};
use crate::fetch::Fetchers;
use crate::limits::HostLimits;
use crate::manifest::{Manifest, PluginKind, ReportRequirements, World};
use crate::runner::{ImportRule, Runner, export_functions};
use crate::sandbox::{CallControl, CallState};

pub use input::{
    ReportAcquisition, ReportBalanceSheet, ReportBalanceSheetRow, ReportConnection,
    ReportConnectionHolding, ReportHeader, ReportHoldingLot, ReportHoldings, ReportJournalRow,
    ReportLightningPnl, ReportNetwork, ReportNetworkSummary, ReportRequest, ReportRow,
    ReportUnusedDesignation,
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
const REPORT_IMPORTS: ImportRule<'static> = ImportRule {
    allowed: None,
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

#[doc = r" One active streaming session against a `streaming-report-plugin` WebAssembly instance."]
pub struct StreamingReportSession<'a> {
    plugin: &'a ReportPlugin,
    exports: &'a StreamingExports,
    store: wasmtime::Store<CallState>,
    instance: Instance,
    zone: Zone,
    secrets: Vec<Vec<u8>>,
}

impl StreamingReportSession<'_> {
    fn secret_slices(&self) -> Vec<&[u8]> {
        self.secrets.iter().map(Vec::as_slice).collect()
    }

    fn failed(&self, message: &str) -> PluginError {
        let slices = self.secret_slices();
        self.plugin.runner.failed(message, &slices)
    }

    #[doc = r" Announces the next network before its gain rows arrive via [`Self::push_gain_rows`]."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound, cancels, traps, or fails."]
    pub fn begin_network(&mut self, summary: &ReportNetworkSummary) -> Result<(), PluginError> {
        let summary = (input::lower_network_summary(summary),);
        let (begun,): UnitResult = self.plugin.runner.call(
            &mut self.store,
            &self.instance,
            &self.exports.begin_network,
            summary,
        )?;
        begun.map_err(|message| self.failed(&message))
    }

    #[doc = r" Pushes a slice of realized-gain rows for the current network in bounded chunks."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound, cancels, traps, or fails."]
    pub fn push_gain_rows(&mut self, rows: &[ReportRow]) -> Result<(), PluginError> {
        let periods = self.plugin.requirements.holding_periods();
        for chunk in rows.chunks(STREAM_CHUNK_ROWS) {
            let lowered: Vec<wit::input::GainRow> = chunk
                .iter()
                .map(|row| input::lower_row(row, periods, self.zone))
                .collect();
            let (pushed,): UnitResult = self.plugin.runner.call(
                &mut self.store,
                &self.instance,
                &self.exports.push_gain_rows,
                (lowered,),
            )?;
            pushed.map_err(|message| self.failed(&message))?;
        }
        Ok(())
    }

    #[doc = r" Pushes a slice of journal posting rows for the tax year in bounded chunks."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound, cancels, traps, or fails."]
    pub fn push_journal_rows(&mut self, rows: &[ReportJournalRow]) -> Result<(), PluginError> {
        for chunk in rows.chunks(STREAM_CHUNK_ROWS) {
            let lowered = input::lower_journal_chunk(chunk, self.zone);
            let (pushed,): UnitResult = self.plugin.runner.call(
                &mut self.store,
                &self.instance,
                &self.exports.push_journal_rows,
                (lowered,),
            )?;
            pushed.map_err(|message| self.failed(&message))?;
        }
        Ok(())
    }

    #[doc = r" Finishes the streaming export and returns the validated output files and document."]
    #[doc = r""]
    #[doc = r"# Errors"]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound, traps, fails, or returns invalid output."]
    pub fn finish(mut self) -> Result<ReportOutput, PluginError> {
        let (rendered,): RenderResult = self.plugin.runner.call(
            &mut self.store,
            &self.instance,
            &self.exports.finish_report,
            (),
        )?;
        let raw = rendered.map_err(|message| self.failed(&message))?;
        let slices = self.secret_slices();
        output::validate(raw).map_err(|reason| PluginError::InvalidOutput {
            plugin: self.plugin.plugin().clone(),
            provider: None,
            reason: redacted(&reason, &slices),
        })
    }
}

impl ReportPlugin {
    #[doc = r" Compiles `wasm`, refusing it if it imports anything."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError::Kind`] for a manifest of another kind, [`PluginError::Load`] for"]
    #[doc = r" bytes that are not a component, [`PluginError::ForbiddenImports`] listing every import,"]
    #[doc = r" and [`PluginError::Interface`] when the manifest's `clams:report` interface is missing."]
    pub fn load(manifest: Manifest, wasm: &[u8], limits: HostLimits) -> Result<Self, PluginError> {
        let plugin = manifest.id().clone();
        let requirements = match (manifest.world(), manifest.report()) {
            (World::ReportV1 | World::StreamingReportV1, Some(requirements)) => {
                requirements.clone()
            }
            (_, _) => {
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
        let version = manifest.interface_version();
        let exports = match manifest.world() {
            World::StreamingReportV1 => {
                let interface = wit::streaming::interface(version);
                let [
                    begin_report,
                    begin_network,
                    push_gain_rows,
                    push_journal_rows,
                    finish_report,
                ] = export_functions(
                    &component,
                    &interface,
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
            }
            World::ReportV1 => {
                let interface = wit::input::interface(version);
                let [render] = export_functions(&component, &interface, ["render"])
                    .map_err(|message| PluginError::Interface { plugin, message })?;
                ReportExports::OneShot(render)
            }
            World::ConnectorV1 | World::CsvTemplateV1 => {
                return Err(PluginError::Kind {
                    plugin,
                    expected: PluginKind::Report,
                    found: manifest.kind(),
                });
            }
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

    #[doc = r" Reports whether this plugin targets `streaming-report-plugin` and supports [`Self::begin_streaming`]."]
    #[must_use]
    pub const fn is_streaming(&self) -> bool {
        matches!(self.exports, ReportExports::Streaming(_))
    }

    #[doc = r" Begins a chunked streaming session against a `streaming-report-plugin` component."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError::Interface`] if the plugin targets one-shot `report-plugin`, or"]
    #[doc = r" [`PluginError`] when initialization fails or is cancelled."]
    pub fn begin_streaming(
        &self,
        header: &ReportHeader,
        control: &CallControl,
    ) -> Result<StreamingReportSession<'_>, PluginError> {
        let ReportExports::Streaming(exports) = &self.exports else {
            return Err(PluginError::Interface {
                plugin: self.plugin().clone(),
                message: "plugin targets report-plugin, not streaming-report-plugin".to_owned(),
            });
        };
        let secrets: Vec<Vec<u8>> = header
            .license
            .iter()
            .flat_map(crate::license::License::secrets)
            .map(<[u8]>::to_vec)
            .collect();
        let slices: Vec<&[u8]> = secrets.iter().map(Vec::as_slice).collect();
        let (mut store, instance) = self.runner.instantiate_with(control, &slices)?;
        let lowered = (header.lower(self.requirements.holding_periods()),);
        let (started,): UnitResult =
            self.runner
                .call(&mut store, &instance, &exports.begin_report, lowered)?;
        if let Err(message) = started {
            return Err(self.runner.failed(&message, &slices));
        }
        Ok(StreamingReportSession {
            plugin: self,
            exports,
            store,
            instance,
            zone: header.tax_year.zone(),
            secrets,
        })
    }

    #[doc = r" Renders `request` once, labelling rows with the manifest's holding-period terms, and"]
    #[doc = r" validates the output."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PluginError`] when the plugin breaks a bound, traps, reports its own failure,"]
    #[doc = r" or returns output that breaks a rule of its world."]
    pub fn render(&self, request: &ReportRequest) -> Result<ReportOutput, PluginError> {
        self.render_with(request, &CallControl::default())
    }

    #[doc = r" Like [`Self::render`], respecting `control`'s cancellation token and deadline."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PluginError`] as [`Self::render`] does, including [`PluginError::Cancelled`]."]
    pub fn render_with(
        &self,
        request: &ReportRequest,
        control: &CallControl,
    ) -> Result<ReportOutput, PluginError> {
        match &self.exports {
            ReportExports::OneShot(render) => {
                let secrets: Vec<&[u8]> = request
                    .license
                    .iter()
                    .flat_map(crate::license::License::secrets)
                    .collect();
                let input = (request.lower(self.requirements.holding_periods()),);
                let ((rendered,), _recorded): (RenderResult, Vec<Vec<u8>>) =
                    self.runner.run_with(control, &secrets, |store, instance| {
                        self.runner.call(store, instance, render, input)
                    })?;
                let raw = rendered.map_err(|message| self.runner.failed(&message, &secrets))?;
                output::validate(raw).map_err(|reason| PluginError::InvalidOutput {
                    plugin: self.plugin().clone(),
                    provider: None,
                    reason: redacted(&reason, &secrets),
                })
            }
            ReportExports::Streaming(_) => {
                let mut session = self.begin_streaming(&request.header(), control)?;
                for network in &request.networks {
                    session.begin_network(&ReportNetworkSummary::from_network(network))?;
                    session.push_gain_rows(&network.rows)?;
                }
                if let Some(entries) = request.journal_entries.as_deref() {
                    session.push_journal_rows(entries)?;
                }
                session.finish()
            }
        }
    }

    const fn plugin(&self) -> &PluginId {
        self.runner.plugin()
    }
}
