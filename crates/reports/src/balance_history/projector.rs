#![doc = r" The projector that samples balances over time."]

use super::{
    AccountSelection, BalanceHistoryError, BalanceHistoryOptions, BalanceHistorySample,
    BalanceHistorySummary,
};
use crate::account_balances::{AccountBalanceMetadata, build_account_balances_report};
use chrono::{DateTime, Utc};
use clams_chart::ChartOfAccounts;
use clams_ledger::{
    AccountId, JournalGroup, JournalId,
    balances::{BalanceBasis, BalanceMovement, BalanceStream, JournalCoverage},
};

#[doc = r" Pure history projection borrowing one immutable display snapshot."]
#[doc = r""]
#[doc = r" Push complete journals in strictly increasing `(timestamp, journal_id)` order."]
#[doc = r" The source must guarantee globally unique IDs and an immutable generation."]
#[doc = r" Push every journal through a cutoff before sampling it; a later journal at"]
#[doc = r" or before that cutoff fails the stream. Cutoffs must strictly increase."]
#[doc = r" Every returned sample is provisional until `finish` succeeds. Any failure"]
#[doc = r" permanently poisons this projector, including errors in metadata."]
#[doc = r""]
#[doc = r" The projector stores current ledger keys and counters, not journal history"]
#[doc = r" or prior samples. All underlying account"]
#[doc = r" metadata is validated before selection, which cannot hide invalid input."]
pub struct BalanceHistoryProjector<'a> {
    chart: &'a ChartOfAccounts,
    metadata: &'a AccountBalanceMetadata,
    stream: BalanceStream,
    options: BalanceHistoryOptions,
    total_accounts: usize,
    total_account_asset_rows: usize,
    total_connection_rows: usize,
    failed: bool,
}
impl<'a> BalanceHistoryProjector<'a> {
    #[doc = r" Validates selection and initializes exact opening state."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a missing selection root or ledger initialization error."]
    pub fn try_new(
        chart: &'a ChartOfAccounts,
        metadata: &'a AccountBalanceMetadata,
        basis: BalanceBasis<'_>,
        coverage: JournalCoverage,
        options: BalanceHistoryOptions,
    ) -> Result<Self, BalanceHistoryError> {
        if let AccountSelection::Subtree(root) = options.selection
            && chart.get(root).is_none()
        {
            return Err(BalanceHistoryError::MissingSelectedAccount(root));
        }
        Ok(Self {
            chart,
            metadata,
            stream: BalanceStream::try_new(basis, coverage)?,
            options,
            total_accounts: 0,
            total_account_asset_rows: 0,
            total_connection_rows: 0,
            failed: false,
        })
    }

    #[doc = r" Processes one ordered whole journal without retaining its postings."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns exact ledger errors or `StreamFailed` after any prior failure."]
    pub fn push(&mut self, journal: &JournalGroup) -> Result<(), BalanceHistoryError> {
        self.require_active()?;
        let result = self.stream.push(journal).map_err(BalanceHistoryError::from);
        self.failed = result.is_err();
        result
    }

    #[doc = "Processes one journal's ordered network movements without requiring that network to balance."]
    #[doc = "# Errors"]
    #[doc = "Returns the same ledger failures as `push`, or `StreamFailed` after a prior failure."]
    pub fn push_movements(
        &mut self,
        at: DateTime<Utc>,
        id: &JournalId,
        movements: &[BalanceMovement],
    ) -> Result<(), BalanceHistoryError> {
        self.require_active()?;
        let result = self
            .stream
            .push_journal_movements(at, id, movements)
            .map_err(BalanceHistoryError::from);
        self.failed = result.is_err();
        result
    }

    #[doc = r" Emits selected owned rows through an inclusive, strictly increasing cutoff."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns ledger, account, metadata, or exact arithmetic errors. All preceding"]
    #[doc = r" samples must be discarded if this or any later operation fails."]
    pub fn sample(
        &mut self,
        cutoff: DateTime<Utc>,
    ) -> Result<BalanceHistorySample, BalanceHistoryError> {
        self.require_active()?;
        let result = self.sample_inner(cutoff);
        self.failed = result.is_err();
        result
    }

    #[doc = r" Finalizes the stream without collecting its previously returned samples."]
    #[doc = r""]
    #[doc = r" Callers must verify source exhaustion through the final cutoff."]
    #[doc = r" Successful finalization validates observed ordering, not caller claims"]
    #[doc = r" of source completeness, global uniqueness or immutable generation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns `StreamFailed` after any earlier failure, or ledger failure."]
    pub fn finish(self) -> Result<BalanceHistorySummary, BalanceHistoryError> {
        self.require_active()?;
        Ok(BalanceHistorySummary {
            ledger: self.stream.finish()?,
            total_accounts: self.total_accounts,
            total_account_asset_rows: self.total_account_asset_rows,
            total_connection_rows: self.total_connection_rows,
        })
    }

    const fn require_active(&self) -> Result<(), BalanceHistoryError> {
        if self.failed {
            Err(BalanceHistoryError::StreamFailed)
        } else {
            Ok(())
        }
    }

    fn sample_inner(
        &mut self,
        cutoff: DateTime<Utc>,
    ) -> Result<BalanceHistorySample, BalanceHistoryError> {
        let projection = self.stream.sample(cutoff)?;
        let report = build_account_balances_report(
            &projection,
            self.chart,
            self.metadata,
            self.options.account_options,
        )?;
        let mut accounts = Vec::new();
        for row in report.accounts() {
            if !selected(self.chart, self.options.selection, row.account().id()) {
                continue;
            }
            self.total_accounts = self
                .total_accounts
                .checked_add(1)
                .ok_or(clams_ledger::balances::BalanceError::CountOverflow)?;
            self.total_account_asset_rows = self
                .total_account_asset_rows
                .checked_add(row.assets().len())
                .ok_or(clams_ledger::balances::BalanceError::CountOverflow)?;
            for asset in row.assets() {
                self.total_connection_rows = self
                    .total_connection_rows
                    .checked_add(asset.connections().len())
                    .ok_or(clams_ledger::balances::BalanceError::CountOverflow)?;
            }
            accounts.push(row.clone());
        }
        Ok(BalanceHistorySample {
            as_of: report.as_of(),
            origin: report.origin().clone(),
            coverage: report.coverage(),
            status: report.status(),
            selection: self.options.selection,
            connection_breakdown: report.connection_breakdown(),
            accounts,
        })
    }
}

fn selected(chart: &ChartOfAccounts, selection: AccountSelection, id: AccountId) -> bool {
    match selection {
        AccountSelection::All => true,
        AccountSelection::Subtree(root) => crate::account_balances::in_subtree(chart, root, id),
    }
}
