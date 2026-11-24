#![doc = r" Turning a disposal's selected rows into a settled outcome with allocated proceeds."]

use clams_ledger::Amount;

use super::entry::{Pending, Selected};
use super::{DisposalTreatment, GainsLedger, LedgerError, RowTerms, SettledDisposal, Settlement};
use crate::realized_gains::{Proceeds, allocate, allocate_non_realization, apply_dual_basis};
use crate::{Basis, EvidenceRef};

impl GainsLedger {
    #[doc = r" Builds the outcome from every selected row and allocates the leg's proceeds."]
    pub(super) fn settle(
        &self,
        pending: Pending,
        settlement: Settlement,
    ) -> Result<SettledDisposal, LedgerError> {
        let mut selections = Vec::with_capacity(pending.selected.len());
        let mut rows = Vec::with_capacity(pending.selected.len());
        let mut loss_bases = Vec::with_capacity(pending.selected.len());
        for Selected {
            selection,
            matched_by,
            adjustment,
            loss_basis,
            grandfathered,
            portfolio,
        } in pending.selected
        {
            rows.push(RowTerms {
                matched_by,
                basis_adjustment: adjustment,
                disallowed_loss: None,
                grandfathered,
                portfolio,
            });
            selections.push(selection);
            loss_bases.push(loss_basis);
        }
        let treatment = pending.input.treatment;
        let selling_expense = pending.input.selling_expense;
        let mut gains = match treatment {
            DisposalTreatment::Taxable => allocate(
                self.scope.clone(),
                pending.input.disposal,
                selections,
                pending.input.leg,
                &pending.input.proceeds,
            )?,
            DisposalTreatment::NonRealization => allocate_non_realization(
                self.scope.clone(),
                pending.input.disposal,
                selections,
                pending.input.leg,
                &pending.input.proceeds,
            )?,
            DisposalTreatment::WriteOff => {
                let precision = self.scope.basis_precision();
                let zero = Proceeds::try_new(
                    self.scope.basis_asset(),
                    precision,
                    Basis::Known(Amount::zero(precision)?),
                    EvidenceRef::try_new("write-off-zero-proceeds")?,
                )?;
                allocate(
                    self.scope.clone(),
                    pending.input.disposal,
                    selections,
                    pending.input.leg,
                    &zero,
                )?
            }
        };
        if treatment != DisposalTreatment::NonRealization {
            apply_dual_basis(&mut gains, &loss_bases)?;
        }
        Ok(SettledDisposal {
            gains,
            settlement,
            rows,
            treatment,
            selling_expense,
        })
    }
}
