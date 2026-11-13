#![doc = "Resolution of the funding spend that closes a channel."]
use super::CloseFailure;
use crate::bitcoin::{
    BitcoinNormalization, BitcoinNormalizationError, BitcoinNormalizationLimits,
    BitcoinNormalizationRequest, InputPurposeClaim, OutputPurposeClaim,
    normalize_bitcoin_transaction,
};
use bitcoin::{Network, OutPoint, Transaction};
use clams_bitcoin::{
    ChainConfirmation, EvidenceRef, InventoryError, InventoryLimits, OwnershipIndex,
    PrevoutInventory, SpentOutputRecord,
};
use clams_journal::{
    bitcoin::{
        InputPurpose, ReconcileError, ResolvedBitcoinTransaction, SpecializedPurpose,
        reconcile_observations,
    },
    channel::{
        ChannelId, ChannelParty, ChannelTransaction, CloseParty, FeeAllocation, FeeSource,
        FeeTreatment, InputDisposition, InputRole, LifecycleFactsError, OutputDisposition,
    },
};

#[doc = r" Facts of one transaction spending the channel funding output."]
#[derive(Clone, Copy)]
pub(crate) struct FundingSpend<'a> {
    pub network: Network,
    pub transaction: &'a Transaction,
    pub funding: &'a SpentOutputRecord,
    pub funding_evidence: &'a EvidenceRef,
    pub observed: &'a EvidenceRef,
    pub confirmation: Option<ChainConfirmation>,
    pub input_purposes: &'a [InputPurposeClaim],
    pub ownership: &'a OwnershipIndex,
}

#[doc = r" Normalizes the transaction and resolves its single funding input."]
#[doc = r""]
#[doc = r" Returns `None` when normalization is incomplete or an input is not the funding input."]
pub(crate) fn resolve_funding_spend<E>(
    spend: FundingSpend<'_>,
    output_purposes: &[OutputPurposeClaim],
    limits: BitcoinNormalizationLimits,
    normalization: &mut Option<BitcoinNormalization>,
) -> Result<Option<ResolvedBitcoinTransaction>, E>
where
    E: From<InventoryError> + From<BitcoinNormalizationError> + From<ReconcileError>,
{
    let inventory = PrevoutInventory::try_new(
        spend.network,
        Vec::new(),
        vec![spend.funding.clone()],
        InventoryLimits::new(1, limits.max_transaction_bytes()),
    )?;
    let mut inputs = spend.input_purposes.to_vec();
    inputs.push(InputPurposeClaim::new(
        spend.funding.outpoint(),
        InputPurpose::Specialized(SpecializedPurpose::ChannelFunding),
        spend.funding_evidence.clone(),
    ));
    let normalized = normalization.insert(normalize_bitcoin_transaction(
        BitcoinNormalizationRequest::new(
            spend.transaction,
            spend.observed,
            spend.confirmation,
            &inputs,
            output_purposes,
        ),
        spend.ownership,
        &inventory,
        limits,
    )?);
    let BitcoinNormalization::Bound { observation, .. } = normalized else {
        return Ok(None);
    };
    let resolved = reconcile_observations(std::slice::from_ref(observation.as_ref()))?;
    if resolved.inputs().iter().any(|input| {
        input.purpose() != InputPurpose::Specialized(SpecializedPurpose::ChannelFunding)
    }) {
        return Ok(None);
    }
    Ok(Some(resolved))
}

#[doc = r" The whole-transaction facts: one funding input, the supplied outputs and fees."]
pub(crate) fn funding_close_transaction(
    resolved: ResolvedBitcoinTransaction,
    funding_outpoint: OutPoint,
    channel_id: &ChannelId,
    outputs: Vec<OutputDisposition>,
    fees: Vec<FeeAllocation>,
) -> Result<ChannelTransaction, LifecycleFactsError> {
    ChannelTransaction::try_new(
        resolved,
        vec![InputDisposition {
            previous_output: funding_outpoint,
            role: InputRole::Funding(channel_id.clone()),
        }],
        outputs,
        fees,
    )
}

#[doc = r" Value of the funding output in satoshis."]
pub(crate) fn funding_capacity_sats(funding: &SpentOutputRecord) -> u64 {
    funding.output().value.to_sat()
}

#[doc = r" Mining-fee and burned-loss allocations, per participant side in funding-key order."]
#[doc = r""]
#[doc = r" `sides` yields each side's whole-satoshi mining fee and its burned loss."]
pub(crate) fn close_fees(
    parties: &[CloseParty],
    sides: impl IntoIterator<Item = SideFees>,
    channel_id: &ChannelId,
) -> Result<Vec<FeeAllocation>, CloseFailure> {
    let mut fees = Vec::new();
    for (side, party) in sides.into_iter().zip(parties) {
        let (mining, losses) = side.msats()?;
        let source = match party.party {
            ChannelParty::Owned {
                lightning_wallet, ..
            } => FeeSource::Lightning {
                channel_id: channel_id.clone(),
                owner: lightning_wallet,
            },
            ChannelParty::External => FeeSource::External,
            ChannelParty::Unknown => FeeSource::Unknown,
        };
        for (amount_msats, treatment) in
            [(mining, FeeTreatment::Mining), (losses, FeeTreatment::Burn)]
        {
            if amount_msats > 0 {
                fees.push(FeeAllocation {
                    source: source.clone(),
                    treatment,
                    amount_msats,
                });
            }
        }
    }
    Ok(fees)
}

#[doc = r" One participant's closing fee evidence in the units its source reports."]
#[derive(Debug, Clone, Copy)]
pub(crate) struct SideFees {
    pub(crate) mining_sat: u64,
    pub(crate) loss_msat: u64,
    pub(crate) loss_sat: u64,
}

impl SideFees {
    fn msats(self) -> Result<(u64, u64), CloseFailure> {
        let mining = clams_ledger::sats_to_msats(self.mining_sat).ok_or(CloseFailure::Limit)?;
        let losses = clams_ledger::sats_to_msats(self.loss_sat)
            .and_then(|loss| loss.checked_add(self.loss_msat))
            .ok_or(CloseFailure::Limit)?;
        Ok((mining, losses))
    }
}

#[doc = r" Whether any participant's ownership is still unknown."]
pub(crate) fn has_unknown_party(parties: &[CloseParty]) -> bool {
    parties
        .iter()
        .any(|party| party.party == ChannelParty::Unknown)
}
