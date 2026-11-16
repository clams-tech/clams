#![doc = r" Channel closes whose owned legs are reported by the reporting node."]
use super::ChannelId;
use super::node_wallet_legs::Legs;
use crate::{AccountRole, ActivityKind, ChannelActivityKind, JournalPlan};
use bitcoin::{Network, OutPoint, Txid};
use clams_ledger::{AssetId, ConnectionId, DateTime, EntrySide, JournalId, Utc};

#[doc = r" Maximum owned outputs one node-wallet close may deliver or leave as claims."]
pub const MAX_NODE_WALLET_CLOSE_OUTPUTS: usize = 128;

#[doc = r" Node-wallet facts for one close transaction of one channel."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletClose {
    #[doc = r" Network and funding outpoint identity."]
    pub channel: ChannelId,
    #[doc = r" Funding outpoint of the closed channel."]
    pub funding: OutPoint,
    #[doc = r" Owner of the channel balance, its claims and the delivered wallet outputs."]
    pub owner: ConnectionId,
    #[doc = r" Exact local channel balance the node removed at close."]
    pub close_msats: u64,
    #[doc = r" Exact owned outputs of the close transaction delivered to the wallet."]
    pub wallet_outputs: Vec<(OutPoint, u64)>,
    #[doc = r" Exact owned outputs of the close transaction awaiting a later claim spend."]
    pub claims: Vec<(OutPoint, u64)>,
    #[doc = r" Exact owned outputs awaiting a later claim spend whose value the peer"]
    #[doc = r" funded outside the node's channel balance, such as this side's anchor of a"]
    #[doc = r" channel the peer opened. Each debits channel claims and credits channel"]
    #[doc = r" close clearing, so it is neither released from the balance nor a cost."]
    pub peer_funded_claims: Vec<(OutPoint, u64)>,
}

#[doc = r" A planned close: the journal and the channel balance neither delivered nor"]
#[doc = r" claimable."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletCloseOutcome {
    #[doc = r" Unmapped journal plan crediting the channel, debiting owned outputs and the close cost."]
    pub plan: JournalPlan,
    #[doc = r" Channel balance not delivered or claimable, in millisatoshis."]
    pub close_cost_msats: u64,
}

#[doc = r" Plans one close from node-wallet legs. Outputs paid to the wallet debit"]
#[doc = r" the wallet asset; outputs a later spend must claim debit channel claims."]
#[doc = r" The channel balance in neither is the close cost: what of this side's balance BOLT 3"]
#[doc = r" spends on the fee, the anchors, its own trimmed HTLCs and its sub-satoshi remainder. It"]
#[doc = r" posts as the close fee and is never a balance oracle: owned outputs above the"]
#[doc = r" reported balance raise the channel credit to the outputs, leaving no close cost."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a zero balance, oversized, foreign or duplicate outputs, overflow,"]
#[doc = r" and invalid IDs."]
pub fn plan_node_wallet_close(
    network: Network,
    txid: Txid,
    timestamp: DateTime<Utc>,
    asset: AssetId,
    close: &NodeWalletClose,
) -> Result<NodeWalletCloseOutcome, String> {
    let credited = NodeWalletClose {
        close_msats: close
            .close_msats
            .max(sum_msats(close.wallet_outputs.iter().chain(&close.claims))?),
        ..close.clone()
    };
    let (mut legs, owned) = owned_close_legs(txid, asset, &credited, 0)?;
    let close_cost_msats = credited
        .close_msats
        .checked_sub(owned)
        .ok_or("node-wallet close amount overflow")?;
    if close_cost_msats > 0 {
        legs.push(
            legs.channel,
            "close-cost",
            EntrySide::Debit,
            close_cost_msats,
            AccountRole::Fee,
        )?;
    }
    Ok(NodeWalletCloseOutcome {
        plan: close_plan(network, txid, timestamp, legs)?,
        close_cost_msats,
    })
}

#[doc = r" Exact total in millisatoshis of outputs given in satoshis."]
pub(super) fn sum_msats<'a>(
    outputs: impl IntoIterator<Item = &'a (OutPoint, u64)>,
) -> Result<u64, String> {
    outputs
        .into_iter()
        .try_fold(0_u64, |total, (_, sats)| {
            sats.checked_mul(1000)
                .and_then(|msats| total.checked_add(msats))
        })
        .ok_or_else(|| "node-wallet amount overflow".to_owned())
}

#[doc = r" Close legs crediting the channel balance and debiting every owned output,"]
#[doc = r" with the exact total of the outputs the balance pays for. Peer-funded claims"]
#[doc = r" balance against channel close clearing and are not in that total."]
#[doc = r" `extra_outputs` counts further outputs the caller posts against the same"]
#[doc = r" output bound."]
pub(super) fn owned_close_legs(
    txid: Txid,
    asset: AssetId,
    close: &NodeWalletClose,
    extra_outputs: usize,
) -> Result<(Legs, u64), String> {
    let count = close
        .wallet_outputs
        .len()
        .checked_add(close.claims.len())
        .and_then(|count| count.checked_add(close.peer_funded_claims.len()))
        .and_then(|count| count.checked_add(extra_outputs))
        .ok_or("node-wallet close output count overflow")?;
    if close.close_msats == 0
        || count > MAX_NODE_WALLET_CLOSE_OUTPUTS
        || close
            .wallet_outputs
            .iter()
            .chain(&close.claims)
            .chain(&close.peer_funded_claims)
            .any(|(outpoint, _)| outpoint.txid != txid)
    {
        return Err("node-wallet close legs are invalid".into());
    }
    let activity = ActivityKind::Channel(ChannelActivityKind::Close);
    let mut legs = Legs::new(
        close.owner,
        asset,
        activity,
        "node-wallet-close",
        crate::instruments::channel(close.owner, close.funding),
    );
    legs.push(
        legs.channel,
        &format!("channel:{}", close.channel),
        EntrySide::Credit,
        close.close_msats,
        AccountRole::LightningAsset,
    )?;
    let delivered = legs.outputs(
        legs.wallet,
        "wallet",
        &close.wallet_outputs,
        EntrySide::Debit,
        AccountRole::WalletAsset,
    )?;
    let claimed = legs.outputs(
        legs.channel,
        "claim",
        &close.claims,
        EntrySide::Debit,
        AccountRole::ChannelClaim,
    )?;
    let peer_funded = legs.outputs(
        legs.channel,
        "claim",
        &close.peer_funded_claims,
        EntrySide::Debit,
        AccountRole::ChannelClaim,
    )?;
    if peer_funded > 0 {
        legs.push(
            legs.channel,
            "peer-funded",
            EntrySide::Credit,
            peer_funded,
            AccountRole::ChannelCloseClearing,
        )?;
    }
    let owned = delivered
        .checked_add(claimed)
        .ok_or("node-wallet close amount overflow")?;
    Ok((legs, owned))
}

pub(super) fn close_plan(
    network: Network,
    txid: Txid,
    timestamp: DateTime<Utc>,
    legs: Legs,
) -> Result<JournalPlan, String> {
    Ok(JournalPlan::new(
        JournalId::new(&format!("node-wallet-close:{network}:{txid}"))
            .map_err(|e| e.to_string())?,
        timestamp,
        legs.activity,
        legs.postings,
    ))
}
