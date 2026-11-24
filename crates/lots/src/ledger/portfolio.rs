#![doc = r" Proportional portfolio cost: remaining acquisition cost times gross price over portfolio value."]
#![doc = r""]
#![doc = r" This is the French method of art. 150 VH bis CGI (form 2086). The fraction uses the gross"]
#![doc = r" price before fees, while fees reduce only the proceeds. A fee leg is not a cession of its"]
#![doc = r" own: its bitcoin leaves the holdings at no cost and with no proceeds, so it changes neither"]
#![doc = r" the remaining acquisition cost nor any gain."]

use clams_ledger::Amount;

use super::entry::{Pending, Selected};
use super::{GainsLedger, LedgerError, MatchedBy, SettledDisposal, Settlement};
use crate::realized_gains::{DisposalLeg, Proceeds, RowSelection, RowSource, SignedAmount};
use crate::{Basis, EvidenceRef, Valuation, fiat_value};

impl GainsLedger {
    #[doc = r" Takes the disposal from the pooled position and costs it as the portfolio's remaining"]
    #[doc = r" acquisition cost times its gross price over the value of all holdings before it, in one"]
    #[doc = r" row. A fee leg is one row of zero cost and zero proceeds."]
    pub(super) fn portfolio_disposal(
        &mut self,
        mut pending: Pending,
        settlement: Settlement,
    ) -> Result<SettledDisposal, LedgerError> {
        if pending.input.leg == DisposalLeg::Fee {
            let proceeds = &pending.input.proceeds;
            pending.input.proceeds = Proceeds::try_new(
                proceeds.asset(),
                proceeds.precision(),
                Basis::Known(Amount::zero(proceeds.precision())?),
                EvidenceRef::try_new("portfolio-fee-not-a-cession")?,
            )?;
            return self.portfolio_row(pending, Basis::Known(self.scope.zero_basis()), settlement);
        }
        let market = pending
            .input
            .market
            .clone()
            .ok_or(LedgerError::MissingMarket)?;
        let holdings = self.holdings()?;
        let cost = self.portfolio_cost(&pending, &market, holdings)?;
        self.portfolio = match (&self.portfolio, &cost) {
            (Basis::Known(remaining), Basis::Known(cost)) => {
                Basis::Known(remaining.checked_sub(*cost)?)
            }
            (Basis::Unknown { .. }, _) => self.portfolio.clone(),
            (Basis::Known(_), Basis::Unknown { reference }) => Basis::Unknown {
                reference: reference.clone(),
            },
        };
        self.portfolio_row(pending, cost, settlement)
    }

    #[doc = r" Takes the leg from the pooled position as one row of the given cost and settles it."]
    fn portfolio_row(
        &mut self,
        mut pending: Pending,
        cost: Basis,
        settlement: Settlement,
    ) -> Result<SettledDisposal, LedgerError> {
        self.position_mut(None).take(pending.unmatched)?;
        if self.holdings()?.value().is_zero() && matches!(self.portfolio, Basis::Known(_)) {
            self.portfolio = Basis::Known(self.scope.zero_basis());
        }
        pending.selected = vec![Selected {
            selection: RowSelection {
                source: RowSource::Pool,
                quantity: pending.unmatched,
                basis: cost,
            },
            matched_by: MatchedBy::Pool,
            adjustment: None,
        }];
        pending.unmatched = Amount::from_msats(0);
        self.settle(pending, settlement)
    }

    fn portfolio_cost(
        &self,
        pending: &Pending,
        market: &Valuation,
        holdings: Amount,
    ) -> Result<Basis, LedgerError> {
        let Basis::Known(remaining) = &self.portfolio else {
            return Ok(self.portfolio.clone());
        };
        let unknown = |reason: &str| -> Result<Basis, LedgerError> {
            Ok(Basis::Unknown {
                reference: EvidenceRef::try_new(&format!(
                    "portfolio-cost-unknown:{reason}:{}",
                    pending.input.disposal.key().id().as_str()
                ))?,
            })
        };
        let price = match market {
            Valuation::Price(price) => price,
            Valuation::Unknown(reference) => {
                return Ok(Basis::Unknown {
                    reference: reference.clone(),
                });
            }
        };
        let Some(proceeds) = pending.input.proceeds.value().known() else {
            return unknown("proceeds");
        };
        let value = fiat_value(holdings, *price, self.scope.basis_precision())?;
        if value.value().is_zero() {
            return unknown("market-value");
        }
        let gross = match pending.input.selling_expense {
            Some(expense) => proceeds.checked_add(SignedAmount::NonNegative(expense))?,
            None => proceeds,
        };
        let SignedAmount::NonNegative(gross) = gross else {
            return Ok(Basis::Known(self.scope.zero_basis()));
        };
        let taken = if gross.value() > value.value() {
            value
        } else {
            gross
        };
        Ok(Basis::Known(
            remaining.split_proportional_floor(taken, value)?.0,
        ))
    }
}
