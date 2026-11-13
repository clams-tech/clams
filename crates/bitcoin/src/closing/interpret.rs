#![doc = r" Interpretation of cooperative channel closes into per-side allocations."]
use super::{
    CloseProtocol, CloseReview, CloseSide, CloseSideAllocation, CooperativeCloseEvidence,
    VerifiedCooperativeClose,
};
use crate::SpentOutputRecord;
use bitcoin::{Transaction, TxOut};
mod allocation;
mod outputs;
use allocation::{SideChain, Split, chain_splits, fee_msat, node_splits, omission_reason};
use outputs::attribute_outputs;

#[doc = r" Interpret one cooperative close from the chain, with the node's figures only where the"]
#[doc = r" chain cannot say."]
#[doc = r""]
#[doc = r" `funding` is the source-reported output the close spends; its value is the channel"]
#[doc = r" capacity. The close is bounded to four million serialized bytes. Each side's output is"]
#[doc = r" found by its shutdown script and posted at its chain value, the actual fee is the funding"]
#[doc = r" value minus the close outputs, and the node's final balances only split what the chain"]
#[doc = r" omits (rounding, trimmed or sacrificed value) when they reconcile exactly with the chain."]
#[doc = r" When they do not, the protocol fee payer bears the whole actual fee. The source's funding"]
#[doc = r" script, outpoint and the close's version, locktime and sequence are trusted, not checked."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed review for unsettled evidence, invalid shutdown scripts, or an output"]
#[doc = r" that cannot be attributed to a side."]
pub fn interpret_cooperative_close(
    close: &Transaction,
    funding: &SpentOutputRecord,
    evidence: &CooperativeCloseEvidence,
) -> Result<VerifiedCooperativeClose, CloseReview> {
    if close.total_size() > crate::MAX_TRANSACTION_BYTES {
        return Err(CloseReview::LimitExceeded);
    }
    if !evidence.settled {
        return Err(CloseReview::UnsettledState);
    }
    let capacity = funding_capacity(funding.output(), evidence)?;
    let payer = match evidence.protocol {
        CloseProtocol::Legacy { funder, .. } => funder,
        CloseProtocol::Simple { closer, .. } => closer,
    };
    let simple = matches!(evidence.protocol, CloseProtocol::Simple { .. });
    if evidence
        .scripts
        .iter()
        .any(|script| !valid_script(script.as_bytes(), evidence.shutdown_anysegwit, simple))
    {
        return Err(CloseReview::InvalidProtocol);
    }
    let attributed = attribute_outputs(&evidence.scripts, &close.output)?;
    let actual_fee_sat = close
        .output
        .iter()
        .try_fold(capacity, |rest, output| {
            rest.checked_sub(output.value.to_sat())
        })
        .ok_or(CloseReview::InvalidAmounts)?;
    let chain = attributed.map(|index| SideChain {
        received_sat: index
            .and_then(|index| close.output.get(index))
            .map_or(0, |output| output.value.to_sat()),
        has_output: index.is_some(),
    });
    let splits = node_splits(evidence, payer, &chain, actual_fee_sat)
        .unwrap_or_else(|| chain_splits(payer, actual_fee_sat));
    let [first_split, second_split] = splits;
    let [first_chain, second_chain] = &chain;
    let [first_index, second_index] = attributed;
    let sides = [
        side_allocation(
            evidence,
            CloseSide::First,
            &first_split,
            first_chain,
            first_index,
        )?,
        side_allocation(
            evidence,
            CloseSide::Second,
            &second_split,
            second_chain,
            second_index,
        )?,
    ];
    Ok(VerifiedCooperativeClose {
        network: evidence.network,
        funding_outpoint: evidence.funding_outpoint,
        txid: close.compute_txid(),
        sides,
        fee_payer: payer,
        negotiated_fee_sat: evidence.fee_sat,
        actual_fee_sat,
        evidence: evidence.evidence.clone(),
    })
}

fn side_allocation(
    evidence: &CooperativeCloseEvidence,
    side: CloseSide,
    split: &Split,
    chain: &SideChain,
    output_index: Option<usize>,
) -> Result<CloseSideAllocation, CloseReview> {
    let script = evidence
        .scripts
        .get(side.index())
        .ok_or(CloseReview::InvalidAmounts)?;
    Ok(CloseSideAllocation {
        funding_key: *evidence
            .funding_keys
            .get(side.index())
            .ok_or(CloseReview::InvalidAmounts)?,
        received_sat: chain.received_sat,
        fee_msat: fee_msat(split).ok_or(CloseReview::InvalidAmounts)?,
        negotiated_fee_sat: split.negotiated_fee_sat,
        rounding_loss_msat: split.rounding_loss_msat,
        omitted_value_sat: split.omitted_value_sat,
        omission: omission_reason(evidence, script, split, chain.has_output),
        output_index: output_index.map(u32::try_from).transpose()?,
    })
}

fn funding_capacity(
    funding: &TxOut,
    evidence: &CooperativeCloseEvidence,
) -> Result<u64, CloseReview> {
    let [first_key, second_key] = evidence.funding_keys;
    if first_key == second_key {
        return Err(CloseReview::FundingMismatch);
    }
    Ok(funding.value.to_sat())
}

fn valid_script(s: &[u8], anysegwit: bool, simple: bool) -> bool {
    match s {
        [0, 20, rest @ ..] => rest.len() == 20,
        [0, 32, rest @ ..] => rest.len() == 32,
        [0x51..=0x60, n @ 2..=40, rest @ ..] => anysegwit && rest.len() == usize::from(*n),
        [0x6a, n @ 6..=75, rest @ ..] | [0x6a, 76, n @ 76..=80, rest @ ..] => {
            simple && rest.len() == usize::from(*n)
        }
        _ => false,
    }
}
const fn dust(s: &[u8]) -> u64 {
    match s {
        [0, 20, ..] => 294,
        [0, 32, ..] => 330,
        [0x51, 2, 0x4e, 0x73] => 240,
        [0x6a, ..] => 0,
        _ => 354,
    }
}
