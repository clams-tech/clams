#![doc = r" Claim sweeps, HTLC resolutions and anchor spends reported by the reporting node."]
use super::node_wallet_legs::Legs;
use crate::{AccountRole, ActivityKind, ChannelActivityKind, JournalPlan};
use bitcoin::{Network, OutPoint, Txid};
use clams_ledger::{AssetId, ConnectionId, DateTime, EntrySide, Instrument, JournalId, Utc};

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
    #[doc = "Anchor child with a known wallet outflow whose destination or fee allocation remains unresolved."]
    UnallocatedAnchor,
    #[doc = r" Claims on a peer's revoked commitment taken by a justice transaction."]
    Penalty,
}

#[doc = r" One channel claim output, at its exact value, with the channel it came from."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeWalletClaim {
    #[doc = r" The claim output."]
    pub outpoint: OutPoint,
    #[doc = r" Its exact value in satoshis."]
    pub sats: u64,
    #[doc = r" Funding outpoint of the channel whose close created the claim, or `None`"]
    #[doc = r" when the node's records do not name that channel."]
    pub funding: Option<OutPoint>,
}

#[doc = r" Node-wallet owned legs of one claim-spending transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletClaimSpend {
    #[doc = r" How the transaction treats the claims it consumes."]
    pub kind: NodeWalletClaimSpendKind,
    #[doc = r" Owner of the consumed claims and of the wallet legs."]
    pub owner: ConnectionId,
    #[doc = r" Recognized claims this transaction consumes, at their recognized value."]
    pub claims: Vec<NodeWalletClaim>,
    #[doc = r" Wallet outputs this transaction spends."]
    pub wallet_inputs: Vec<(bitcoin::OutPoint, u64)>,
    #[doc = r" Outputs of this transaction paid to the wallet."]
    pub wallet_outputs: Vec<(bitcoin::OutPoint, u64)>,
    #[doc = r" Outputs of this transaction a later spend must claim."]
    pub continuations: Vec<NodeWalletClaim>,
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
#[doc = r" debit channel claims. An unallocated anchor outflow goes to close clearing."]
#[doc = r" For a fully attributed spend the residual is the wallet fee, posted against"]
#[doc = r" the close that created the claims."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a sweep or resolution without claims, an anchor spend without claims"]
#[doc = r" or wallet inputs, an unallocated anchor spend without wallet inputs, outputs"]
#[doc = r" of another transaction, oversized or duplicate legs, overflow, and invalid IDs."]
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
        NodeWalletClaimSpendKind::Anchor | NodeWalletClaimSpendKind::UnallocatedAnchor => {
            ChannelActivityKind::Anchor
        }
        NodeWalletClaimSpendKind::Penalty => ChannelActivityKind::Penalty,
    });
    let mut legs = Legs::new(
        spend.owner,
        asset,
        activity,
        "node-wallet-claim-spend",
        fee_instrument(spend),
    );
    let consumed = legs.claims("claim", &spend.claims, EntrySide::Credit)?;
    let withdrawn = legs.outputs(
        legs.wallet,
        "wallet-input",
        &spend.wallet_inputs,
        EntrySide::Credit,
        AccountRole::WalletAsset,
    )?;
    let delivered = legs.outputs(
        legs.wallet,
        "wallet",
        &spend.wallet_outputs,
        EntrySide::Debit,
        AccountRole::WalletAsset,
    )?;
    let continued = legs.claims("continuation", &spend.continuations, EntrySide::Debit)?;
    let inputs = consumed
        .checked_add(withdrawn)
        .ok_or("node-wallet claim spend amount overflow")?;
    let outputs = delivered
        .checked_add(continued)
        .ok_or("node-wallet claim spend amount overflow")?;
    let Some(residual) = inputs.checked_sub(outputs) else {
        return Ok(NodeWalletClaimSpendOutcome::OutputsExceedInputs {
            outputs_msats: outputs,
        });
    };
    let unresolved = spend.kind == NodeWalletClaimSpendKind::UnallocatedAnchor;
    let fee_msats = if unresolved { 0 } else { residual };
    if residual > 0 {
        legs.push(
            legs.channel,
            if unresolved { "unallocated" } else { "fee" },
            EntrySide::Debit,
            residual,
            if unresolved {
                AccountRole::ChannelCloseClearing
            } else {
                AccountRole::Fee
            },
        )?;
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

#[doc = r" The fee is paid from the consumed claims: it lands on their channel when they"]
#[doc = r" all came from one, on the wallet for an anchor spend that consumes none, and"]
#[doc = r" otherwise on the owner's unattributed instrument."]
fn fee_instrument(spend: &NodeWalletClaimSpend) -> Instrument {
    let mut fundings = spend.claims.iter().map(|claim| claim.funding);
    match fundings.next() {
        None => Instrument::wallet(spend.owner),
        Some(first) if fundings.all(|funding| funding == first) => {
            crate::instruments::channel_or_unattributed(spend.owner, first)
        }
        Some(_) => Instrument::unattributed(spend.owner),
    }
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
        NodeWalletClaimSpendKind::Anchor => {
            !spend.claims.is_empty() || !spend.wallet_inputs.is_empty()
        }
        NodeWalletClaimSpendKind::UnallocatedAnchor => !spend.wallet_inputs.is_empty(),
    };
    let foreign = spend
        .wallet_outputs
        .iter()
        .map(|(outpoint, _)| outpoint)
        .chain(spend.continuations.iter().map(|claim| &claim.outpoint))
        .any(|outpoint| outpoint.txid != txid);
    if !required || foreign || count > MAX_NODE_WALLET_CLAIM_SPEND_LEGS {
        return Err("node-wallet claim spend legs are invalid".into());
    }
    Ok(())
}
