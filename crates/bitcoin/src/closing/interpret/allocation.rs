#![doc = r" Fee and balance splits between the sides of a cooperative close."]
use super::{CloseProtocol, CloseSide, CooperativeCloseEvidence, dust};
use crate::closing::CloseOmission;
use bitcoin::ScriptBuf;

#[doc = r" One side's split of its pre-close balance into output, fee and losses."]
#[derive(Clone, Copy)]
pub(super) struct Split {
    pub(super) negotiated_fee_sat: u64,
    pub(super) rounding_loss_msat: u64,
    pub(super) omitted_value_sat: u64,
}

pub(super) struct SideChain {
    pub(super) received_sat: u64,
    pub(super) has_output: bool,
}

#[doc = r" Splits each node balance around the chain output, or `None` when the node's figures"]
#[doc = r" cannot be reconciled with the chain output values and the actual fee."]
pub(super) fn node_splits(
    evidence: &CooperativeCloseEvidence,
    payer: CloseSide,
    chain: &[SideChain; 2],
    actual_fee_sat: u64,
) -> Option<[Split; 2]> {
    let mut total_fee_msat = 0_u64;
    let mut splits = [None; 2];
    for (index, slot) in splits.iter_mut().enumerate() {
        let balance_msat = *evidence.final_balances_msat.get(index)?;
        let side = chain.get(index)?;
        let negotiated_fee_sat = if index == payer.index() {
            evidence.fee_sat
        } else {
            0
        };
        let omitted_value_sat = (balance_msat / 1000)
            .checked_sub(negotiated_fee_sat)?
            .checked_sub(side.received_sat)?;
        let op_return = evidence.scripts.get(index)?.is_op_return();
        if omitted_value_sat > 0 && side.has_output && !op_return {
            return None;
        }
        let split = Split {
            negotiated_fee_sat,
            rounding_loss_msat: balance_msat % 1000,
            omitted_value_sat,
        };
        total_fee_msat = total_fee_msat.checked_add(fee_msat(&split)?)?;
        *slot = Some(split);
    }
    let [Some(first), Some(second)] = splits else {
        return None;
    };
    (total_fee_msat == actual_fee_sat.checked_mul(1000)?).then_some([first, second])
}

#[doc = r" The chain-only split: the protocol fee payer bears the whole actual fee."]
pub(super) fn chain_splits(payer: CloseSide, actual_fee_sat: u64) -> [Split; 2] {
    [0, 1].map(|index| Split {
        negotiated_fee_sat: if index == payer.index() {
            actual_fee_sat
        } else {
            0
        },
        rounding_loss_msat: 0,
        omitted_value_sat: 0,
    })
}

pub(super) fn fee_msat(split: &Split) -> Option<u64> {
    split
        .negotiated_fee_sat
        .checked_add(split.omitted_value_sat)?
        .checked_mul(1000)?
        .checked_add(split.rounding_loss_msat)
}

pub(super) fn omission_reason(
    evidence: &CooperativeCloseEvidence,
    script: &ScriptBuf,
    split: &Split,
    has_output: bool,
) -> Option<CloseOmission> {
    if script.is_op_return() {
        return Some(CloseOmission::OpReturn);
    }
    if has_output || split.omitted_value_sat == 0 {
        return None;
    }
    let threshold = match evidence.protocol {
        CloseProtocol::Legacy {
            dust_limits_sat, ..
        } => *dust_limits_sat.iter().max().unwrap_or(&0),
        CloseProtocol::Simple { .. } => dust(script.as_bytes()),
    };
    Some(if split.omitted_value_sat < threshold {
        CloseOmission::Dust
    } else {
        CloseOmission::Voluntary
    })
}
