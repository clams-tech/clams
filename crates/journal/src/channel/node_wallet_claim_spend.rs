#![doc = r" Claim sweeps, HTLC resolutions and anchor spends reported by the reporting node."]
use super::node_wallet_legs::Legs;
use crate::{AccountRole, ActivityKind, ChannelActivityKind, JournalPlan};
use bitcoin::{Network, Txid};
use clams_ledger::{AssetId, ConnectionId, DateTime, EntrySide, JournalId, Utc};

#[doc = r" Maximum owned inputs and outputs one node-wallet claim spend may carry."]
pub const MAX_NODE_WALLET_CLAIM_SPEND_LEGS: usize = 256;

#[doc = r" What a node-wallet claim spend does with the claims it consumes."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeWalletClaimSpendKind {
    #[doc = r" Claims swept to the wallet."]
    Sweep,
    #[doc = r" HTLC claims resolved on chain, possibly into continuation claims."]
    HtlcResolution,
    #[doc = r" Wallet value spent beside an anchor to raise a close's package fee."]
    Anchor,
    #[doc = r" Claims on a peer's revoked commitment taken by a justice transaction."]
    Penalty,
}

#[doc = r" Node-wallet owned legs of one claim-spending transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletClaimSpend {
    #[doc = r" How the transaction treats the claims it consumes."]
    pub kind: NodeWalletClaimSpendKind,
    #[doc = r" Owner of the consumed claims and of the wallet legs."]
    pub owner: ConnectionId,
    #[doc = r" Recognized claims this transaction consumes, at their recognized value."]
    pub claims: Vec<(bitcoin::OutPoint, u64)>,
    #[doc = r" Wallet outputs this transaction spends."]
    pub wallet_inputs: Vec<(bitcoin::OutPoint, u64)>,
    #[doc = r" Outputs of this transaction paid to the wallet."]
    pub wallet_outputs: Vec<(bitcoin::OutPoint, u64)>,
    #[doc = r" Outputs of this transaction a later spend must claim."]
    pub continuations: Vec<(bitcoin::OutPoint, u64)>,
}

#[doc = r" A planned claim spend or the reason its owned legs cannot balance."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletClaimSpendOutcome {
    #[doc = r" Journal consuming claims and wallet inputs into owned outputs and a fee."]
    Planned {
        #[doc = r" Unmapped journal plan."]
        plan: JournalPlan,
        #[doc = r" Owned input value not returned to an owned output, in millisatoshis."]
        fee_msats: u64,
    },
    #[doc = r" Owned outputs exceed the owned inputs."]
    OutputsExceedInputs {
        #[doc = r" Total owned output value in millisatoshis."]
        outputs_msats: u64,
    },
}

#[doc = r" Plans one claim spend. Consumed claims credit channel claims, wallet inputs"]
#[doc = r" credit the wallet asset, wallet outputs debit it and continuation claims"]
#[doc = r" debit channel claims. The owned value left over is the fee, posted against"]
#[doc = r" the close that created the claims; the caller has already proven it equals"]
#[doc = r" the consensus fee for a fully owned transaction."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a sweep or resolution without claims, an anchor spend without wallet"]
#[doc = r" inputs, outputs of another transaction, oversized or duplicate legs,"]
#[doc = r" overflow, and invalid IDs."]
pub fn plan_node_wallet_claim_spend(
    network: Network,
    txid: Txid,
    timestamp: DateTime<Utc>,
    asset: AssetId,
    spend: &NodeWalletClaimSpend,
) -> Result<NodeWalletClaimSpendOutcome, String> {
    validate(txid, spend)?;
    let activity = ActivityKind::Channel(match spend.kind {
        NodeWalletClaimSpendKind::Sweep => ChannelActivityKind::Sweep,
        NodeWalletClaimSpendKind::HtlcResolution => ChannelActivityKind::HtlcResolution,
        NodeWalletClaimSpendKind::Anchor => ChannelActivityKind::Anchor,
        NodeWalletClaimSpendKind::Penalty => ChannelActivityKind::Penalty,
    });
    let mut legs = Legs::new(spend.owner, asset, activity, "node-wallet-claim-spend");
    let consumed = legs.outputs(
        "claim",
        &spend.claims,
        EntrySide::Credit,
        AccountRole::ChannelClaim,
    )?;
    let withdrawn = legs.outputs(
        "wallet-input",
        &spend.wallet_inputs,
        EntrySide::Credit,
        AccountRole::WalletAsset,
    )?;
    let delivered = legs.outputs(
        "wallet",
        &spend.wallet_outputs,
        EntrySide::Debit,
        AccountRole::WalletAsset,
    )?;
    let continued = legs.outputs(
        "continuation",
        &spend.continuations,
        EntrySide::Debit,
        AccountRole::ChannelClaim,
    )?;
    let inputs = consumed
        .checked_add(withdrawn)
        .ok_or("node-wallet claim spend amount overflow")?;
    let outputs = delivered
        .checked_add(continued)
        .ok_or("node-wallet claim spend amount overflow")?;
    let Some(fee_msats) = inputs.checked_sub(outputs) else {
        return Ok(NodeWalletClaimSpendOutcome::OutputsExceedInputs {
            outputs_msats: outputs,
        });
    };
    if fee_msats > 0 {
        legs.push("fee", EntrySide::Debit, fee_msats, AccountRole::Fee)?;
    }
    let plan = JournalPlan::new(
        JournalId::new(&format!("node-wallet-claim-spend:{network}:{txid}"))
            .map_err(|e| e.to_string())?,
        timestamp,
        activity,
        legs.postings,
    );
    Ok(NodeWalletClaimSpendOutcome::Planned { plan, fee_msats })
}

fn validate(txid: Txid, spend: &NodeWalletClaimSpend) -> Result<(), String> {
    let count = [
        spend.claims.len(),
        spend.wallet_inputs.len(),
        spend.wallet_outputs.len(),
        spend.continuations.len(),
    ]
    .into_iter()
    .try_fold(0_usize, usize::checked_add)
    .ok_or("node-wallet claim spend leg count overflow")?;
    let required = match spend.kind {
        NodeWalletClaimSpendKind::Sweep
        | NodeWalletClaimSpendKind::HtlcResolution
        | NodeWalletClaimSpendKind::Penalty => !spend.claims.is_empty(),
        NodeWalletClaimSpendKind::Anchor => !spend.wallet_inputs.is_empty(),
    };
    let foreign = spend
        .wallet_outputs
        .iter()
        .chain(&spend.continuations)
        .any(|(outpoint, _)| outpoint.txid != txid);
    if !required || foreign || count > MAX_NODE_WALLET_CLAIM_SPEND_LEGS {
        return Err("node-wallet claim spend legs are invalid".into());
    }
    Ok(())
}
