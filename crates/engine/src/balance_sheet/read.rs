#![doc = "Prepared balance sheet read bound to one generation and its fixed request."]

use clams_chart::ChartOfAccounts;
use clams_ledger::balances::{BalanceBasis, BalanceKey, BalanceMovement};
use clams_reports::account_balances::AccountBalanceMetadata;
use clams_storage_sqlite::api::PublishedGeneration;
use clams_storage_sqlite::api::journal::JournalWindow;

use super::{BalanceSheetReadError, BalanceSheetReceipt, BalanceSheetRequest, check_cancelled};
use crate::{CancellationToken, EngineJournalRead, EngineRead};

#[doc = r" One selected balance-sheet generation and its fixed request, bound to a committed read."]
#[doc = r""]
#[doc = r" The selected proof and copied request stay private so metadata and calculation cannot be"]
#[doc = r" combined with a different generation or set of verification limits."]
pub struct PreparedBalanceSheetRead<'read, 'engine, 'opening> {
    pub(super) read: &'read EngineRead<'engine>,
    pub(super) generation: PublishedGeneration,
    pub(super) request: BalanceSheetRequest<'opening>,
}

impl<'engine> EngineRead<'engine> {
    #[doc = r" Selects and verifies the active generation once for metadata and balance calculation."]
    #[doc = r""]
    #[doc = r" The returned handle remains bound to this read snapshot and a copy of `request`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns cancellation, publication selection, integrity, or storage errors."]
    pub fn prepare_balance_sheet<'read, 'opening>(
        &'read self,
        request: &BalanceSheetRequest<'opening>,
        cancellation: &CancellationToken,
    ) -> Result<PreparedBalanceSheetRead<'read, 'engine, 'opening>, BalanceSheetReadError> {
        check_cancelled(cancellation)?;
        let generation =
            crate::Engine::select_active_generation_from_read(self.view(), cancellation)?;
        Ok(PreparedBalanceSheetRead {
            read: self,
            generation,
            request: *request,
        })
    }

    #[doc = r" Builds a native-asset balance sheet from the active generation and effective journals."]
    #[doc = r""]
    #[doc = r" Source coverage, issue evidence, metadata exclusions and account overrides"]
    #[doc = r" come from this committed view. The caller supplies chart, asset units and"]
    #[doc = r" explicit starting-position authority; no complete-history assertion is inferred."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns absence/staleness, integrity, override, bounds, cancellation,"]
    #[doc = r" ordering, exact arithmetic, chart or metadata errors without a partial result."]
    pub fn balance_sheet(
        &self,
        request: &BalanceSheetRequest<'_>,
        chart: &ChartOfAccounts,
        metadata: &AccountBalanceMetadata,
        cancellation: &CancellationToken,
    ) -> Result<BalanceSheetReceipt, BalanceSheetReadError> {
        check_cancelled(cancellation)?;
        self.prepare_balance_sheet(request, cancellation)?
            .calculate(chart, metadata, cancellation)
    }
}

impl PreparedBalanceSheetRead<'_, '_, '_> {
    #[doc = r" Loads the selected generation's complete catalogue snapshot without reselecting it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns generation metadata, read-limit, or storage decoding errors."]
    pub fn generation_report_metadata(
        &self,
    ) -> Result<clams_storage_sqlite::api::journal::JournalReportMetadata, BalanceSheetReadError>
    {
        let reader = EngineJournalRead::open(self.read, self.request.read_limits)?;
        Ok(reader.generation_report_metadata()?)
    }

    #[doc = r" Calculates from the same selected proof and the request copied at preparation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns cancellation, override, bounds, arithmetic, chart, metadata, or read errors."]
    pub fn calculate(
        &self,
        chart: &ChartOfAccounts,
        metadata: &AccountBalanceMetadata,
        cancellation: &CancellationToken,
    ) -> Result<BalanceSheetReceipt, BalanceSheetReadError> {
        check_cancelled(cancellation)?;
        super::networks::calculate(self, chart, metadata, cancellation)
    }

    pub(super) fn movements(
        &self,
        reader: &EngineJournalRead<'_>,
        cancellation: &CancellationToken,
    ) -> Result<(Vec<BalanceMovement>, usize, usize), BalanceSheetReadError> {
        let request = &self.request;
        if let Some(from) = request.from
            && from > request.as_of
        {
            return Err(clams_storage_sqlite::api::StorageError::InvalidInput(
                "balance sheet --from must not be after --as-of".to_owned(),
            )
            .into());
        }
        let Some(window) = window(request) else {
            return Ok((Vec::new(), 0, 0));
        };
        check_cancelled(cancellation)?;
        let counts = reader.window_counts(&window)?;
        let scanned = usize::try_from(counts.journals).map_err(
            crate::ProjectionError::invalid_because("journal count exceeds platform capacity"),
        )?;
        let excluded = usize::try_from(counts.excluded).map_err(
            crate::ProjectionError::invalid_because("excluded count exceeds platform capacity"),
        )?;
        let movements = reader.window_movements(&window)?;
        check_cancelled(cancellation)?;
        let movements = movements
            .into_iter()
            .map(|movement| BalanceMovement {
                key: BalanceKey::new(movement.account_id, movement.asset_id, movement.instrument),
                side: movement.side,
                amount: movement.amount,
            })
            .collect::<Vec<_>>();
        Ok((movements, scanned, excluded))
    }
}

fn window(request: &BalanceSheetRequest<'_>) -> Option<JournalWindow> {
    let time_from = match request.basis {
        BalanceBasis::Opening(opening) => Some(opening.as_of().checked_add_nanos(1)?),
        BalanceBasis::Inception | BalanceBasis::Unknown | _ => request.from,
    };
    Some(JournalWindow {
        time_from,
        time_to: request.as_of,
    })
}
