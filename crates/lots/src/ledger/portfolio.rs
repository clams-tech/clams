#![doc = r" Proportional portfolio cost: remaining acquisition cost times gross price over portfolio value."]
#![doc = r""]
#![doc = r" This is the French method of art. 150 VH bis CGI (form 2086). The fraction uses the gross"]
#![doc = r" price before fees, while fees reduce only the proceeds. A fee leg is not a cession of its"]
#![doc = r" own: its bitcoin leaves the holdings at no cost and with no proceeds, so it changes neither"]
#![doc = r" the remaining acquisition cost nor any gain."]

use clams_ledger::Amount;

use super::entry::{Pending, Selected};
use super::{
    DisposalTreatment, GainsLedger, LedgerError, MatchedBy, PortfolioTerms, SettledDisposal,
    Settlement,
};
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
            return self.portfolio_row(
                pending,
                Basis::Known(self.scope.zero_basis()),
                None,
                settlement,
            );
        }
        let pta_before = self.portfolio.clone();
        let holdings = self.holdings()?;
        let (cost, portfolio_value) = if pending.input.treatment == DisposalTreatment::Taxable {
            let market = pending
                .input
                .market
                .clone()
                .ok_or(LedgerError::MissingMarket)?;
            self.portfolio_cost(&pending, &market, holdings)?
        } else {
            let cost = match &self.portfolio {
                Basis::Known(remaining) if !holdings.value().is_zero() => Basis::Known(
                    remaining
                        .split_proportional_floor(pending.unmatched, holdings)?
                        .0,
                ),
                other @ (Basis::Known(_) | Basis::Unknown { .. }) => other.clone(),
            };
            (cost, None)
        };
        self.portfolio = match (&self.portfolio, &cost) {
            (Basis::Known(remaining), Basis::Known(cost)) => {
                Basis::Known(remaining.checked_sub(*cost)?)
            }
            (Basis::Unknown { .. }, _) => self.portfolio.clone(),
            (Basis::Known(_), Basis::Unknown { reference }) => Basis::Unknown {
                reference: reference.clone(),
            },
        };
        let pta_after =
            if self.holdings()? == pending.unmatched && matches!(self.portfolio, Basis::Known(_)) {
                Basis::Known(self.scope.zero_basis())
            } else {
                self.portfolio.clone()
            };
        let terms = PortfolioTerms {
            portfolio_value,
            pta_before,
            pta_after,
        };
        self.portfolio_row(pending, cost, Some(terms), settlement)
    }

    #[doc = r" Takes the leg from the pooled position as one row of the given cost and settles it."]
    fn portfolio_row(
        &mut self,
        mut pending: Pending,
        cost: Basis,
        portfolio: Option<PortfolioTerms>,
        settlement: Settlement,
    ) -> Result<SettledDisposal, LedgerError> {
        self.position_mut(None).take(pending.unmatched)?;
        if self.holdings()?.value().is_zero() && matches!(self.portfolio, Basis::Known(_)) {
            self.portfolio = Basis::Known(self.scope.zero_basis());
        }
        pending.selected.push(Selected {
            selection: RowSelection {
                source: RowSource::Pool,
                quantity: pending.unmatched,
                basis: cost,
            },
            matched_by: MatchedBy::Pool,
            adjustment: None,
            loss_basis: None,
            grandfathered: false,
            portfolio,
        });
        pending.unmatched = Amount::from_msats(0);
        self.settle(pending, settlement)
    }

    fn portfolio_cost(
        &self,
        pending: &Pending,
        market: &Valuation,
        holdings: Amount,
    ) -> Result<(Basis, Option<Amount>), LedgerError> {
        let Basis::Known(remaining) = &self.portfolio else {
            return Ok((self.portfolio.clone(), None));
        };
        let unknown = |reason: &str| -> Result<(Basis, Option<Amount>), LedgerError> {
            Ok((
                Basis::Unknown {
                    reference: EvidenceRef::try_new(&format!(
                        "portfolio-cost-unknown:{reason}:{}",
                        pending.input.disposal.key().id().as_str()
                    ))?,
                },
                None,
            ))
        };
        let price = match market {
            Valuation::Price(price) => price,
            Valuation::Unknown(reference) => {
                return Ok((
                    Basis::Unknown {
                        reference: reference.clone(),
                    },
                    None,
                ));
            }
        };
        let value = fiat_value(holdings, *price, self.scope.basis_precision())?;
        if value.value().is_zero() {
            return unknown("market-value");
        }
        let Some(proceeds) = pending.input.proceeds.value().known() else {
            return Ok((unknown("proceeds")?.0, Some(value)));
        };
        let total_qty = pending.input.disposal.quantity();
        let gf_qty = total_qty.checked_sub(pending.unmatched)?;
        let active_proceeds = active_signed_share(proceeds, gf_qty, total_qty)?;
        let active_expense = pending
            .input
            .selling_expense
            .map(|expense| active_amount_share(expense, gf_qty, total_qty))
            .transpose()?;
        let gross = match active_expense {
            Some(expense) => active_proceeds.checked_add(SignedAmount::NonNegative(expense))?,
            None => active_proceeds,
        };
        let SignedAmount::NonNegative(gross) = gross else {
            return Ok((Basis::Known(self.scope.zero_basis()), Some(value)));
        };
        let taken = if gross.value() > value.value() {
            value
        } else {
            gross
        };
        Ok((
            Basis::Known(remaining.split_proportional_floor(taken, value)?.0),
            Some(value),
        ))
    }
}

fn active_amount_share(
    total: Amount,
    grandfathered: Amount,
    disposal_quantity: Amount,
) -> Result<Amount, LedgerError> {
    if grandfathered.value().is_zero() {
        return Ok(total);
    }
    let (_, remainder) = total.split_proportional_floor(grandfathered, disposal_quantity)?;
    Ok(remainder)
}

fn active_signed_share(
    total: SignedAmount,
    grandfathered: Amount,
    disposal_quantity: Amount,
) -> Result<SignedAmount, LedgerError> {
    if grandfathered.value().is_zero() {
        return Ok(total);
    }
    let (_, remainder) = total
        .magnitude()
        .split_proportional_floor(grandfathered, disposal_quantity)?;
    Ok(match total {
        SignedAmount::Negative(_) if !remainder.value().is_zero() => {
            SignedAmount::Negative(remainder)
        }
        SignedAmount::NonNegative(_) | SignedAmount::Negative(_) => {
            SignedAmount::NonNegative(remainder)
        }
    })
}
