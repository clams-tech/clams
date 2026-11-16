#![doc = r" Turning a disposal's selected rows into a settled outcome with allocated proceeds."]

use super::entry::{Pending, Selected};
use super::{GainsLedger, LedgerError, RowTerms, SettledDisposal, Settlement};
use crate::realized_gains::allocate;

impl GainsLedger {
    #[doc = r" Builds the outcome from every selected row and allocates the leg's proceeds."]
    pub(super) fn settle(
        &self,
        pending: Pending,
        settlement: Settlement,
    ) -> Result<SettledDisposal, LedgerError> {
        let mut selections = Vec::with_capacity(pending.selected.len());
        let mut rows = Vec::with_capacity(pending.selected.len());
        for Selected {
            selection,
            matched_by,
            adjustment,
        } in pending.selected
        {
            rows.push(RowTerms {
                matched_by,
                basis_adjustment: adjustment,
                disallowed_loss: None,
            });
            selections.push(selection);
        }
        Ok(SettledDisposal {
            gains: allocate(
                self.scope.clone(),
                pending.input.disposal,
                selections,
                pending.input.leg,
                &pending.input.proceeds,
            )?,
            settlement,
            rows,
        })
    }
}
