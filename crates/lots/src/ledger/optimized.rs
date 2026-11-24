#![doc = r" Tax-optimized selection: each disposal takes the lots that minimize tax at its own price."]

use std::num::NonZeroU128;

use super::entry::Pending;
use super::{GainsLedger, LedgerError};
use crate::pool::DisposalPrice;
use crate::realized_gains::SignedAmount;
use crate::{CostMethod, CustodyId, LotSelection};

impl GainsLedger {
    #[doc = r" Takes the disposal's unmatched quantity in the method's order. Under tax-optimized with"]
    #[doc = r" known proceeds the order depends on the disposal's price and date; otherwise it is the pool's."]
    pub(super) fn take_in_order(
        &mut self,
        pending: &Pending,
        location: Option<CustodyId>,
    ) -> Result<Vec<LotSelection>, LedgerError> {
        let quantity = pending.unmatched;
        let price = match (self.policy.method(), pending.input.proceeds.value().known()) {
            (CostMethod::TaxOptimized { long_term }, Some(proceeds)) => {
                NonZeroU128::new(quantity.value().mantissa().unsigned_abs()).map(|units| {
                    let price = match proceeds {
                        SignedAmount::NonNegative(amount) => DisposalPrice::NonNegative(
                            amount.value().mantissa().unsigned_abs(),
                            units,
                        ),
                        SignedAmount::Negative(_) => DisposalPrice::Negative,
                    };
                    (long_term, price)
                })
            }
            _ => None,
        };
        let Some((long_term, price)) = price else {
            return Ok(self.pool_mut(location).take(quantity)?);
        };
        let disposed = pending.input.disposal.recognized_at();
        let zone = self.policy.time_zone();
        let pool = self.pool_mut(location);
        let takes = pool.optimized_takes(quantity, price, |lot| {
            long_term.met(lot.acquisition().recognized_at(), disposed, &zone)
        })?;
        let mut prepared = pool.prepare_takes(takes)?;
        let selections = std::mem::take(&mut prepared.selections);
        pool.commit(prepared);
        Ok(selections)
    }
}
