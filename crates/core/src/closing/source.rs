#![doc = "Cooperative closing as a close source."]
use super::{
    ClosingEvidence, ClosingFailure, ClosingProcessingLimits, ClosingRequest, bindings, bounds,
    transaction,
};
use crate::channel_close::{CloseHeader, CloseParties, CloseSource};
use crate::channel_close::{
    FundingSpend, SideFees, close_fees, funding_capacity_sats, funding_close_transaction,
    resolve_funding_spend,
};
use clams_bitcoin::closing::CloseProtocol;
use clams_bitcoin::closing::{
    CloseReview as ProtocolReview, VerifiedCooperativeClose, interpret_cooperative_close,
};
use clams_journal::channel::CloseKind;
use clams_journal::channel::{ChannelClose, CloseParty};

impl<'a> CloseSource<'a> for ClosingRequest<'a> {
    type Evidence = ClosingEvidence;
    type Verified = VerifiedCooperativeClose;
    type ProtocolReview = ProtocolReview;

    fn check_bounds(self, limits: ClosingProcessingLimits) -> Result<(), ClosingFailure> {
        bounds::validate_bounds(self, limits)
    }

    fn interpret(self) -> Result<VerifiedCooperativeClose, ProtocolReview> {
        interpret_cooperative_close(self.transaction, self.funding, self.protocol)
    }

    fn parties(self, verified: &VerifiedCooperativeClose) -> Result<CloseParties, ClosingFailure> {
        Ok(Ok(bindings::parties(self, verified)?))
    }

    fn normalize(
        self,
        verified: &VerifiedCooperativeClose,
        parties: Vec<CloseParty>,
        limits: ClosingProcessingLimits,
        normalization: &mut Option<crate::bitcoin::BitcoinNormalization>,
    ) -> Result<Option<ChannelClose>, ClosingFailure> {
        let Some(resolved) = resolve_funding_spend::<ClosingFailure>(
            FundingSpend {
                network: self.network,
                transaction: self.transaction,
                funding: self.funding,
                funding_evidence: &self.protocol.evidence[0],
                observed: self.observed,
                confirmation: self.confirmation,
                input_purposes: self.input_purposes,
                ownership: self.ownership,
            },
            self.output_purposes,
            limits.normalization,
            normalization,
        )?
        else {
            return Ok(None);
        };
        let channel_id =
            crate::bitcoin::funding_channel_id(self.network, verified.funding_outpoint())?;
        let Some(outputs) = transaction::outputs(self, &resolved) else {
            return Ok(None);
        };
        let fees = close_fees(
            &parties,
            verified.sides().iter().map(|side| SideFees {
                mining_sat: side.negotiated_fee_sat(),
                loss_msat: side.rounding_loss_msat(),
                loss_sat: side.omitted_value_sat(),
            }),
            &channel_id,
        )?;
        let transaction = funding_close_transaction(
            resolved,
            verified.funding_outpoint(),
            &channel_id,
            outputs,
            fees,
        )?;
        let kind = match self.protocol.protocol {
            CloseProtocol::Legacy { funder, .. } => CloseKind::CooperativeLegacy {
                funder: super::bindings::side(self.protocol, funder),
            },
            CloseProtocol::Simple { closer, .. } => CloseKind::CooperativeSimple {
                closer: super::bindings::side(self.protocol, closer),
            },
        };
        let capacity_sats = funding_capacity_sats(self.funding);
        Ok(Some(ChannelClose {
            channel_id,
            funding_outpoint: verified.funding_outpoint(),
            capacity_sats,
            kind,
            transaction,
            parties,
        }))
    }
}

impl<'a> From<ClosingRequest<'a>> for CloseHeader<'a> {
    fn from(request: ClosingRequest<'a>) -> Self {
        Self::new(
            request.network,
            [request.archive, request.snapshot, request.observed],
            request.confirmation,
            request.transaction,
            request.spends,
            [request.protocol.network, request.ownership.network()],
        )
    }
}
