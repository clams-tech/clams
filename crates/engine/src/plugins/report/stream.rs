#![doc = r" Chunked streaming delivery for `streaming-report-plugin` exports."]

use clams_plugin_host::{
    ReportJournalRow, ReportOutput, ReportPlugin, ReportRow, StreamingReportSession,
};
use clams_reports::journal_entries::{JournalEntriesProjector, ReportRange, ReportStreamLimits};
use clams_storage_sqlite::api::journal::{JournalPageQuery, JournalReadLimits};

use super::datasets::journal_row_from_report;
use super::gains_convert::{network_summary, report_row};
use super::{ExportedNetwork, ReportExportError, ReportExportRequest};
use crate::journal_entries::{JournalEntriesRequest, prepare, visit_effective_journals};
use crate::lots::{LotsError, RealizedGainsError, RealizedGainsReceipt, RealizedGainsRequest};
use crate::{CancellationToken, EngineRead, JournalEntriesReadError};

const STREAM_CHUNK_ROWS: usize = 4_096;

pub(super) fn render_streaming(
    read: &EngineRead<'_>,
    plugin: &ReportPlugin,
    request: &ReportExportRequest,
    header: &clams_plugin_host::ReportHeader,
    control: &clams_plugin_host::CallControl,
    btc_code: &str,
    cancellation: &CancellationToken,
) -> Result<(ReportOutput, Vec<ExportedNetwork>), ReportExportError> {
    let mut session = plugin.begin_streaming(header, control)?;
    let mut exported = Vec::new();
    let requirements = plugin.requirements();
    if requirements.wants(clams_plugin_host::ReportDataset::RealizedGains) {
        let range = clams_reports::realized_gains::GainsRange::try_new(
            Some(request.tax_year.start()),
            Some(request.tax_year.end()),
        )
        .map_err(RealizedGainsError::from)?;
        let selected = match &request.network {
            Some(network) => vec![network.clone()],
            None => read
                .report_networks(JournalReadLimits::default())
                .map_err(LotsError::from)
                .map_err(RealizedGainsError::from)?,
        };
        for net in selected {
            if cancellation.is_cancelled() {
                return Err(ReportExportError::Cancelled);
            }
            let receipts = read.realized_gains(
                &RealizedGainsRequest {
                    fiat: request.fiat.clone(),
                    policy: request.policy.clone(),
                    network: Some(net),
                    read_limits: JournalReadLimits::default(),
                    range,
                    limits: request.limits,
                },
                cancellation,
            )?;
            for receipt in &receipts {
                stream_network(&mut session, receipt, btc_code, cancellation)?;
                exported.push(ExportedNetwork {
                    network: receipt.network.clone(),
                    status: receipt.status,
                    rows: receipt.rows().len(),
                });
            }
        }
    }
    if requirements.wants(clams_plugin_host::ReportDataset::JournalEntries) {
        stream_journal_entries(read, request, cancellation, &mut session)?;
    }
    let output = session.finish()?;
    Ok((output, exported))
}

fn stream_network(
    session: &mut StreamingReportSession<'_>,
    receipt: &RealizedGainsReceipt,
    btc_code: &str,
    cancellation: &CancellationToken,
) -> Result<(), ReportExportError> {
    let summary = network_summary(receipt, btc_code);
    session.begin_network(&summary)?;
    let mut chunk_rows: Vec<ReportRow> =
        Vec::with_capacity(STREAM_CHUNK_ROWS.min(receipt.rows().len()));
    for row in receipt.rows() {
        if cancellation.is_cancelled() {
            return Err(ReportExportError::Cancelled);
        }
        chunk_rows.push(report_row(row, btc_code));
        if chunk_rows.len() == STREAM_CHUNK_ROWS {
            session.push_gain_rows(&chunk_rows)?;
            chunk_rows.clear();
        }
    }
    if !chunk_rows.is_empty() {
        session.push_gain_rows(&chunk_rows)?;
    }
    Ok(())
}

fn stream_journal_entries(
    read: &EngineRead<'_>,
    request: &ReportExportRequest,
    cancellation: &CancellationToken,
    session: &mut StreamingReportSession<'_>,
) -> Result<(), ReportExportError> {
    let range = ReportRange::try_new(Some(request.tax_year.start()), Some(request.tax_year.end()))
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let limits = ReportStreamLimits::try_new(1_000_000, 4_000_000, 10_000)
        .map_err(|error| ReportExportError::Metadata(error.to_string()))?;
    let je_request = JournalEntriesRequest {
        range,
        limits,
        max_materialized_bytes: u64::MAX,
    };
    let context = prepare(read, cancellation).map_err(ReportExportError::JournalEntries)?;
    let mut projector = JournalEntriesProjector::new(range, context.coverage, limits);
    let mut buffer: Vec<ReportJournalRow> = Vec::with_capacity(STREAM_CHUNK_ROWS);
    let mut plugin_error: Option<clams_plugin_host::PluginError> = None;
    let visit_result = visit_effective_journals(
        read,
        &je_request,
        &JournalPageQuery::default(),
        cancellation,
        |journal, annotation| {
            let Some(batch) =
                projector.project_annotated(journal, &context.metadata, annotation)?
            else {
                return Ok(());
            };
            for row in batch.rows() {
                buffer.push(journal_row_from_report(row));
                if buffer.len() >= STREAM_CHUNK_ROWS {
                    if let Err(error) = session.push_journal_rows(&buffer) {
                        plugin_error = Some(error);
                        return Err(JournalEntriesReadError::Cancelled);
                    }
                    buffer.clear();
                }
            }
            Ok(())
        },
    );
    if let Some(error) = plugin_error {
        return Err(error.into());
    }
    visit_result.map_err(ReportExportError::JournalEntries)?;
    projector
        .finish()
        .map_err(|error| ReportExportError::JournalEntries(error.into()))?;
    if !buffer.is_empty() {
        session.push_journal_rows(&buffer)?;
    }
    Ok(())
}
