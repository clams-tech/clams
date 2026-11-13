#![doc = "Preflight evidence checks run before planning a channel transaction."]
use super::{
    ChannelReviewReason, ChannelTransaction, FeeSource, InputDisposition, InputRole,
    OutputDisposition, OutputRole,
};

pub(super) struct PreflightEvidence<'a> {
    pub(super) inputs: Vec<(&'a InputDisposition, u64)>,
    pub(super) outputs: Vec<(&'a OutputDisposition, &'a crate::bitcoin::OutputFact)>,
    pub(super) timestamp: Option<clams_ledger::DateTime<clams_ledger::Utc>>,
}

pub(super) fn preflight(
    transaction: &ChannelTransaction,
    require_chain_confirmation: bool,
) -> Result<PreflightEvidence<'_>, ChannelReviewReason> {
    if require_chain_confirmation && transaction.timestamp().is_none() {
        return Err(ChannelReviewReason::Unconfirmed);
    }
    let mut inputs = Vec::with_capacity(transaction.inputs().len());
    for (fact, disposition) in transaction
        .transaction()
        .inputs()
        .iter()
        .zip(transaction.inputs())
    {
        let Some(amount_sats) = fact.amount_sats() else {
            return Err(ChannelReviewReason::MissingInputAmount {
                previous_output: fact.previous_output(),
            });
        };
        inputs.push((disposition, amount_sats));
    }
    if let Some(input) = transaction
        .inputs()
        .iter()
        .find(|input| input.role == InputRole::Unknown)
    {
        return Err(ChannelReviewReason::UnknownInputRole {
            previous_output: input.previous_output,
        });
    }
    if let Some(output) = transaction
        .outputs()
        .iter()
        .find(|output| output.role == OutputRole::Unknown)
    {
        return Err(ChannelReviewReason::UnknownOutputRole { vout: output.vout });
    }
    if let Some(reason) = transaction
        .fee_allocations()
        .iter()
        .position(|allocation| allocation.source == FeeSource::Unknown)
        .map(|allocation_index| ChannelReviewReason::UnknownFeePayer { allocation_index })
    {
        return Err(reason);
    }
    let timestamp = transaction.timestamp();
    let mut outputs = Vec::with_capacity(transaction.outputs().len());
    outputs.extend(transaction.outputs_with_facts());
    Ok(PreflightEvidence {
        inputs,
        outputs,
        timestamp,
    })
}
