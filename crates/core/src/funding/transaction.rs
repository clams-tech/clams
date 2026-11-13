#![doc = "Normalization of funding transactions."]
use super::{FundingFailure, FundingProcessingLimits, FundingRequest};
use crate::bitcoin::{
    BitcoinNormalization, BitcoinNormalizationRequest, OutputPurposeClaim,
    normalize_bitcoin_transaction,
};
use clams_journal::{
    bitcoin::{
        InputPurpose, OutputPurpose, Ownership, ResolvedBitcoinTransaction, SpecializedPurpose,
        reconcile_observations,
    },
    channel::{
        ChannelTransaction, FundingChannel, InputDisposition, InputRole, OutputDisposition,
        OutputRole,
    },
};

pub(super) fn normalize(
    request: FundingRequest<'_>,
    channels: &[FundingChannel],
    limits: FundingProcessingLimits,
) -> Result<Option<ChannelTransaction>, FundingFailure> {
    let by_vout = channels
        .iter()
        .map(|channel| (channel.funding_outpoint.vout, channel))
        .collect::<std::collections::BTreeMap<_, _>>();
    let inputs = request.input_purposes.to_vec();
    let mut outputs = request.output_purposes.to_vec();

    for protocol in request.protocol {
        if !by_vout.contains_key(&protocol.outpoint.vout) {
            return Err(FundingFailure::Binding(protocol.outpoint));
        }
        outputs.push(OutputPurposeClaim::new(
            protocol.outpoint.vout,
            OutputPurpose::Specialized(SpecializedPurpose::ChannelFunding),
            protocol.evidence.clone(),
        ));
    }
    let normalization = normalize_bitcoin_transaction(
        BitcoinNormalizationRequest::new(
            request.transaction,
            request.observed,
            request.confirmation,
            &inputs,
            &outputs,
        ),
        request.ownership,
        request.prevouts,
        limits.normalization,
    )?;
    let BitcoinNormalization::Bound { observation, .. } = normalization else {
        return Ok(None);
    };
    let resolved = reconcile_observations(std::slice::from_ref(observation.as_ref()))?;
    if resolved.inputs().iter().any(|input| {
        input.purpose() != InputPurpose::Ordinary || input.ownership() == Ownership::Unknown
    }) || resolved.outputs().iter().any(|output| {
        let reserved = by_vout.contains_key(&output.vout());
        if reserved {
            output.purpose() != OutputPurpose::Specialized(SpecializedPurpose::ChannelFunding)
        } else {
            !matches!(
                output.purpose(),
                OutputPurpose::Ordinary | OutputPurpose::Burn
            ) || (output.purpose() != OutputPurpose::Burn
                && output.ownership() == Ownership::Unknown)
        }
    }) {
        return Ok(None);
    }
    build_transaction(request, &by_vout, resolved).map(Some)
}

fn build_transaction(
    request: FundingRequest<'_>,
    by_vout: &std::collections::BTreeMap<u32, &FundingChannel>,
    resolved: ResolvedBitcoinTransaction,
) -> Result<ChannelTransaction, FundingFailure> {
    let inputs = resolved
        .inputs()
        .iter()
        .map(|input| {
            let role = match input.ownership() {
                Ownership::Owned(wallet) => InputRole::Wallet(wallet),
                Ownership::OutsideScope => InputRole::External,
                Ownership::Unknown => InputRole::Unknown,
            };
            InputDisposition {
                previous_output: input.previous_output(),
                role,
            }
        })
        .collect();
    let outputs = resolved
        .outputs()
        .iter()
        .map(|output| {
            let role = if let Some(channel) = by_vout.get(&output.vout()) {
                OutputRole::Funding(channel.channel_id.clone())
            } else if output.purpose() == OutputPurpose::Burn {
                OutputRole::Unspendable
            } else {
                match output.ownership() {
                    Ownership::Owned(wallet) => OutputRole::Wallet(wallet),
                    Ownership::OutsideScope => OutputRole::External,
                    Ownership::Unknown => OutputRole::Unknown,
                }
            };
            OutputDisposition {
                vout: output.vout(),
                role,
            }
        })
        .collect();
    Ok(ChannelTransaction::try_new(
        resolved,
        inputs,
        outputs,
        request
            .fees
            .iter()
            .map(|fee| fee.allocation.clone())
            .collect(),
    )?)
}
