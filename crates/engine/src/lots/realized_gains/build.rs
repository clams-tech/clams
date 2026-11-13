#![doc = "Realized gains report: folds the generation under a lot method and values each disposal."]

use std::collections::BTreeSet;

use clams_ledger::{Amount, JournalId};
use clams_lots::{Disposed, EvidenceRef, InventoryOrigin, Leg};
use clams_rates::{CurrencyPair, UtcHour};
use clams_reports::realized_gains::{DisposalLeg, GainsProjector, GainsRange};

use super::types::{
    DisposalRate, RealizedGainsError, RealizedGainsReceipt, RealizedGainsRequest, ValuedDisposal,
};
use super::valuation::{
    Valuation, journal_proceeds, treat_fees, unreported_proceeds, value_disposal,
};
use crate::EngineRead;
use crate::lots::{LotsError, LotsRequest, folded::snapshot};
use crate::rates::RatesError;

struct Stream<'read, 'engine> {
    read: &'read EngineRead<'engine>,
    pair: CurrencyPair,
    range: GainsRange,
    projector: GainsProjector,
    disposals: Vec<ValuedDisposal>,
    rate_gap_disposals: u64,
    fee_cost: Amount,
}

impl Stream<'_, '_> {
    #[doc = r" Projects one disposal and the fee leg its payment carries, if any."]
    #[doc = r""]
    #[doc = r" An attached fee is valued first, because its value comes off the principal's proceeds"]
    #[doc = r" as a selling expense. A fee with no principal is a disposal whose whole known value is a"]
    #[doc = r" fee cost."]
    fn disposal(
        &mut self,
        disposed: &Disposed,
        fee: Option<&Disposed>,
        unpaired: &BTreeSet<JournalId>,
    ) -> Result<(), RealizedGainsError> {
        if !self
            .range
            .contains(disposed.outcome.disposal.recognized_at())
        {
            self.project(disposed, None)?;
            return fee.map_or(Ok(()), |fee| self.project(fee, None));
        }
        let valuation = self.value(disposed, unpaired)?;
        let fee_valuation = fee.map(|fee| self.value(fee, unpaired)).transpose()?;
        let treated = treat_fees(disposed.leg, valuation, fee_valuation)?;
        if let Some(value) = treated.fee_cost {
            self.fee_cost = self.fee_cost.checked_add(value)?;
        }
        self.project(disposed, Some(treated.disposal))?;
        match (fee, treated.fee) {
            (Some(fee), Some(valuation)) => self.project(fee, Some(valuation)),
            _ => Ok(()),
        }
    }

    fn project(
        &mut self,
        disposed: &Disposed,
        valued: Option<Valuation>,
    ) -> Result<(), RealizedGainsError> {
        let leg = match disposed.leg {
            Leg::Principal => DisposalLeg::Principal,
            Leg::Fee => DisposalLeg::Fee,
        };
        let outcome = &disposed.outcome;
        let proceeds = match &valued {
            Some(valuation) => valuation.proceeds.clone(),
            None => unreported_proceeds(outcome)?,
        };
        match (self.projector.project(outcome, leg, &proceeds)?, valued) {
            (Some(gains), Some(valuation)) => {
                if matches!(
                    valuation.rate,
                    DisposalRate::Stale { .. } | DisposalRate::Missing { .. }
                ) {
                    self.rate_gap_disposals = self.rate_gap_disposals.saturating_add(1);
                }
                self.disposals.push(ValuedDisposal {
                    gains,
                    rate: valuation.rate,
                });
                Ok(())
            }
            (Some(_), None) => Err(RealizedGainsError::Inconsistent),
            (None, _) => Ok(()),
        }
    }

    fn value(
        &self,
        disposed: &Disposed,
        unpaired: &BTreeSet<JournalId>,
    ) -> Result<Valuation, RealizedGainsError> {
        let outcome = &disposed.outcome;
        let journal = JournalId::new(clams_lots::journal_evidence_id(
            outcome.disposal.evidence(),
        )?)
        .map_err(LotsError::from)?;
        if disposed.leg == Leg::Principal && unpaired.contains(&journal) {
            return journal_proceeds(outcome, None);
        }
        if let Some(total) = disposed.proceeds {
            return journal_proceeds(outcome, Some(total));
        }
        let hour = UtcHour::floor_unix_seconds(outcome.disposal.recognized_at().timestamp())
            .map_err(RatesError::from)?;
        let lookup = self.read.exchange_rate(&self.pair, hour)?;
        value_disposal(outcome, &self.pair, hour, lookup)
    }
}

impl EngineRead<'_> {
    #[doc = r" Folds the active journal generation under the requested lot method and computes realized"]
    #[doc = r" gains and losses in separate source networks, valuing each disposal in `request.fiat` at the stored"]
    #[doc = r" rate for its recognition hour."]
    #[doc = r""]
    #[doc = r" Principal proceeds use a matching manual price before recorded trade settlement,"]
    #[doc = r" shared over the selected lots pro rata by quantity. Other disposals are valued"]
    #[doc = r" from stored rates and never the network. A disposal without a usable rate keeps"]
    #[doc = r" explicitly unknown proceeds and its rows are marked, so the report is never presented as"]
    #[doc = r" complete when evidence is missing. Out-of-period dispositions are still validated."]
    #[doc = r""]
    #[doc = r" Fee bitcoin is a disposal of its own, valued at the rate for its hour. A fee attached to"]
    #[doc = r" a sale or payment is also deducted from that disposal's proceeds as a selling expense, up"]
    #[doc = r" to those proceeds. Any other known fee value is reported as `fee_cost`. Purchase fees"]
    #[doc = r" are already in the acquired lot's settled cost."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a missing or stale generation, storage failures, journals that do not fold,"]
    #[doc = r" rejected streams from the pure calculation, and bound or arithmetic failures."]
    pub fn realized_gains(
        &self,
        request: &RealizedGainsRequest,
    ) -> Result<Vec<RealizedGainsReceipt>, RealizedGainsError> {
        let networks = self
            .report_networks(request.read_limits)
            .map_err(LotsError::from)?;
        let selected = match &request.network {
            Some(network) => vec![network.clone()],
            None => networks,
        };
        selected
            .into_iter()
            .map(|network| self.realized_gains_network(request, network))
            .collect()
    }

    fn realized_gains_network(
        &self,
        request: &RealizedGainsRequest,
        network: String,
    ) -> Result<RealizedGainsReceipt, RealizedGainsError> {
        let lots = LotsRequest::registered(
            self,
            &request.fiat,
            request.method,
            Some(network),
            None,
            request.read_limits,
        )?;
        let folded = self.lot_disposals(&lots)?;
        let reference = EvidenceRef::try_new(&snapshot(
            &folded.generation,
            request.method,
            &folded.network,
        ))
        .map_err(crate::lots::LotsError::from)?;
        let projector = GainsProjector::try_new(
            folded.scope.clone(),
            request.method,
            InventoryOrigin::Inception {
                reference: reference.clone(),
            },
            request.range,
            reference,
            folded.coverage.clone(),
            request.limits,
        )?;
        let mut stream = Stream {
            read: self,
            pair: CurrencyPair::btc_to(request.fiat.clone()),
            range: request.range,
            projector,
            disposals: Vec::new(),
            rate_gap_disposals: 0,
            fee_cost: Amount::zero(folded.scope.basis_precision())?,
        };
        let mut legs = folded.legs.iter().peekable();
        while let Some(disposed) = legs.next() {
            let fee = legs.next_if(|next| {
                disposed.leg == Leg::Principal
                    && next.leg == Leg::Fee
                    && next.outcome.disposal.key() == disposed.outcome.disposal.key()
            });
            stream.disposal(disposed, fee, &folded.unpaired)?;
        }
        let report = stream.projector.finish()?;
        let status = report.status();
        let rows = super::provenance::rows(self, &lots, &stream.disposals, &folded.assets)?;
        Ok(RealizedGainsReceipt {
            rows,
            network: folded.network,
            report,
            fiat: request.fiat.clone(),
            rate_gap_disposals: stream.rate_gap_disposals,
            fee_cost: stream.fee_cost,
            history_gaps: folded.history_gaps,
            status,
            generation: folded.generation,
            root_revision: folded.root_revision,
        })
    }
}
