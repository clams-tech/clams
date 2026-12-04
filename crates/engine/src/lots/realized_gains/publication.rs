#![doc = "Atomically publishes realized-gains CSV as a report file with retained previous output and byte bounds."]

use std::{io, path::PathBuf};

use clams_ledger::{Amount, Revision};
use clams_reports::ReportStatus;
use clams_reports::realized_gains::GainsTotals;
use clams_storage_sqlite::api::PublishedGeneration;
use uuid::Uuid;

use super::{RealizedGainsError, RealizedGainsRequest};
use crate::lots::LotsError;
use crate::{
    CancellationToken, Engine, ProjectionError,
    report_file::{self, ReportFilePublication, ReportFileRequest},
};

#[doc = "Selected realized gains and the explicit CSV destination and output bound."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct RealizedGainsCsvRequest {
    #[doc = "Currency, networks, method and half-open disposal period."]
    pub report: RealizedGainsRequest,
    #[doc = "CSV destination outside the active book."]
    pub destination: PathBuf,
    #[doc = "Unique staging and preserved-file identity for this publication."]
    pub operation_id: Uuid,
    #[doc = "Maximum encoded CSV bytes, including its header."]
    pub max_csv_bytes: u64,
}

impl RealizedGainsCsvRequest {
    #[doc = "Builds a realized-gains CSV export request."]
    #[must_use]
    pub const fn new(
        report: RealizedGainsRequest,
        destination: PathBuf,
        operation_id: Uuid,
        max_csv_bytes: u64,
    ) -> Self {
        Self {
            report,
            destination,
            operation_id,
            max_csv_bytes,
        }
    }
}

#[doc = "One exported network's completeness, row count and the totals the CSV rows omit."]
#[non_exhaustive]
#[derive(Debug)]
pub struct RealizedGainsCsvNetwork {
    #[doc = "Exact retained source network."]
    pub network: String,
    #[doc = "Overall report status, including supporting history and unresolved fees."]
    pub status: ReportStatus,
    #[doc = "Selected acquisition rows written for this network."]
    pub row_count: usize,
    #[doc = "Known subtotals and missing quantities over the network's selected disposals."]
    pub totals: GainsTotals,
    #[doc = "Disposal legs in the period whose proceeds lack a usable rate."]
    pub rate_gap_disposals: u64,
    #[doc = "Spends that no earlier posting funded."]
    pub history_gaps: u64,
    #[doc = "Known value of fees with no sale or payment attached."]
    pub fee_cost: Amount,
    #[doc = "Losses in the period disallowed by loss deferral and carried into replacement lots."]
    pub disallowed_loss: Amount,
}

#[doc = "Published CSV location, preservation receipt and per-network report status."]
#[non_exhaustive]
#[derive(Debug)]
pub struct RealizedGainsCsvReceipt {
    #[doc = "Published CSV path."]
    pub destination: PathBuf,
    #[doc = "Preserved previous destination, absent for a newly created file."]
    pub preserved_previous: Option<PathBuf>,
    #[doc = "Journal generation shared by all network sections."]
    pub generation: PublishedGeneration,
    #[doc = "Root revision represented by the report snapshot."]
    pub root_revision: Revision,
    #[doc = "Exported networks and their individual status."]
    pub networks: Vec<RealizedGainsCsvNetwork>,
    #[doc = "Encoded CSV file size."]
    pub file_bytes: u64,
}

impl Engine {
    #[doc = "Computes all selected networks and publishes one CSV using atomic replacement."]
    #[doc = "Existing output is preserved by the same hard-link publication used for journal CSV."]
    #[doc = "Report status must accompany the row-only file, including when every row is complete."]
    #[doc = "# Errors"]
    #[doc = "Returns report, destination, byte-limit, write or durable-publication failures."]
    #[doc = "Failures before rename leave the destination unchanged; a failed directory sync after"]
    #[doc = "rename identifies visible output and its preserved predecessor in the error."]
    pub fn write_realized_gains_csv(
        &mut self,
        request: &RealizedGainsCsvRequest,
        cancellation: &CancellationToken,
    ) -> Result<RealizedGainsCsvReceipt, RealizedGainsError> {
        let reports = self
            .read()
            .map_err(LotsError::from)?
            .realized_gains(&request.report, cancellation)?;
        let first =
            reports
                .first()
                .ok_or(LotsError::Projection(ProjectionError::InvalidRequest(
                    "no selected gains network",
                )))?;
        let fiat = first.fiat.as_str();
        let publication = report_file::publish(
            self.root_path(),
            &self.seams.fs,
            &ReportFileRequest {
                destination: request.destination.clone(),
                operation_id: request.operation_id,
                max_file_bytes: request.max_csv_bytes,
            },
            |output| {
                super::export::write_receipts(output, fiat, &reports).map_err(io::Error::other)
            },
        )
        .map_err(LotsError::from)?;
        let ReportFilePublication {
            destination,
            preserved_previous,
            file_bytes,
        } = publication;
        Ok(RealizedGainsCsvReceipt {
            destination,
            preserved_previous,
            file_bytes,
            generation: first.generation.clone(),
            root_revision: first.root_revision,
            networks: reports
                .iter()
                .map(|report| RealizedGainsCsvNetwork {
                    network: report.network.clone(),
                    status: report.status,
                    row_count: report.rows().len(),
                    totals: report.report.totals().clone(),
                    rate_gap_disposals: report.rate_gap_disposals,
                    history_gaps: report.history_gaps,
                    fee_cost: report.fee_cost,
                    disallowed_loss: report.disallowed_loss,
                })
                .collect(),
        })
    }
}
