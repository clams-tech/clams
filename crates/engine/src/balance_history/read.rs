#![doc = "Pins calendar history requests, catalogue reads and calculations to one committed view."]

use clams_chart::ChartOfAccounts;
use clams_reports::{account_balances::AccountBalanceMetadata, balance_history::SampleSchedule};
use clams_storage_sqlite::api::{PublishedGeneration, journal::JournalReportMetadata};

use super::{
    BalanceHistoryReadError, BalanceHistoryReceipt, BalanceHistoryRequest, check_cancelled,
};
use crate::{CancellationToken, EngineJournalRead, EngineRead};

#[doc = "A copied calendar request and selected generation bound to one Engine read."]
pub struct PreparedBalanceHistoryRead<'read, 'engine> {
    pub(super) read: &'read EngineRead<'engine>,
    pub(super) generation: PublishedGeneration,
    pub(super) request: BalanceHistoryRequest,
    pub(super) schedule: SampleSchedule,
}

impl<'engine> EngineRead<'engine> {
    #[doc = "Validates calendar cutoffs and selects the active generation once."]
    #[doc = "# Errors"]
    #[doc = "Returns calendar, cancellation, publication selection or storage failures."]
    pub fn prepare_balance_history<'read>(
        &'read self,
        request: &BalanceHistoryRequest,
        cancellation: &CancellationToken,
    ) -> Result<PreparedBalanceHistoryRead<'read, 'engine>, BalanceHistoryReadError> {
        check_cancelled(cancellation)?;
        let schedule = SampleSchedule::try_new(
            request.from,
            request.to,
            &request.timezone,
            request.interval,
            super::MAX_HISTORY_SAMPLES,
        )?;
        let generation =
            crate::Engine::select_active_generation_from_read(self.view(), cancellation)?;
        Ok(PreparedBalanceHistoryRead {
            read: self,
            generation,
            request: *request,
            schedule,
        })
    }
}

impl PreparedBalanceHistoryRead<'_, '_> {
    #[doc = "Reads catalogue facts from the same pinned publication used by calculation."]
    #[doc = "# Errors"]
    #[doc = "Returns generation metadata, configured page-limit or storage decoding errors."]
    pub fn generation_report_metadata(
        &self,
    ) -> Result<JournalReportMetadata, BalanceHistoryReadError> {
        Ok(
            EngineJournalRead::open(self.read, self.request.read_limits)?
                .generation_report_metadata()?,
        )
    }

    #[doc = "Returns all network samples only after every bounded projector finishes successfully."]
    #[doc = "# Errors"]
    #[doc = "Returns cancellation, source, exact arithmetic or metadata failures."]
    pub fn calculate(
        &self,
        chart: &ChartOfAccounts,
        metadata: &AccountBalanceMetadata,
        cancellation: &CancellationToken,
    ) -> Result<BalanceHistoryReceipt, BalanceHistoryReadError> {
        check_cancelled(cancellation)?;
        super::project::calculate(self, chart, metadata, cancellation)
    }
}
