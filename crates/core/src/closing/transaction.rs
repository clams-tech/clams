#![doc = "Outputs of a cooperative closing transaction."]
use super::ClosingRequest;
use crate::bitcoin::output_at;
use clams_journal::{
    bitcoin::{OutputPurpose, Ownership},
    channel::{OutputDisposition, OutputRole},
};

pub(super) fn outputs(
    request: ClosingRequest<'_>,
    resolved: &clams_journal::bitcoin::ResolvedBitcoinTransaction,
) -> Option<Vec<OutputDisposition>> {
    let mut outputs = Vec::new();
    for output in resolved.outputs() {
        let role = if output_at(request.transaction, output.vout())
            .is_some_and(|raw| raw.script_pubkey.is_op_return())
        {
            if output.purpose() != OutputPurpose::Burn {
                return None;
            }
            OutputRole::Unspendable
        } else {
            if output.purpose() != OutputPurpose::Ordinary {
                return None;
            }
            match output.ownership() {
                Ownership::Owned(wallet) => OutputRole::Wallet(wallet),
                Ownership::OutsideScope => OutputRole::External,
                Ownership::Unknown => return None,
            }
        };
        outputs.push(OutputDisposition {
            vout: output.vout(),
            role,
        });
    }
    Some(outputs)
}
