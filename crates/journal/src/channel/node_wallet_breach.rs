#![doc = r" Closes by a revoked commitment, whose penalty the reporting node reports."]
use super::node_wallet_close::{NodeWalletClose, close_plan, owned_close_legs, sum_msats};
use crate::{AccountRole, ActivityKind, ChannelActivityKind, JournalPlan};
use bitcoin::{Network, OutPoint, Txid};
use clams_ledger::{AssetId, DateTime, EntrySide, Utc};

#[doc = r" Which side published the revoked commitment a breach close confirms."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWalletBreach {
    #[doc = r" The peer published it; this side's owned outputs include what it takes"]
    #[doc = r" from the peer through its justice spends."]
    PeerRevoked,
    #[doc = r" This side published it and the peer took these outputs, each at its"]
    #[doc = r" exact consensus value."]
    LocalRevoked {
        #[doc = r" Outputs of this side's revoked commitment the peer's penalty took."]
        taken: Vec<(OutPoint, u64)>,
    },
}

#[doc = r" A planned breach close."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletBreachOutcome {
    #[doc = r" Unmapped journal plan crediting the channel against owned outputs, penalty"]
    #[doc = r" income, penalty loss and the close cost."]
    pub plan: JournalPlan,
    #[doc = r" Owned outputs above the channel balance, in millisatoshis."]
    pub penalty_income_msats: u64,
    #[doc = r" Value the peer's penalty took, in millisatoshis."]
    pub penalty_loss_msats: u64,
    #[doc = r" Channel balance neither owned, taken nor earned, in millisatoshis."]
    pub close_cost_msats: u64,
}

#[doc = r" Plans the close of a channel by a revoked commitment. The channel balance"]
#[doc = r" the node removed is credited and every owned output debited, as for any"]
#[doc = r" node-wallet close. When the peer revoked, owned outputs above that"]
#[doc = r" balance are penalty income; when this side revoked, the outputs the peer"]
#[doc = r" took are a penalty loss. The remaining balance is the close cost."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a zero balance, oversized, foreign or duplicate outputs, overflow,"]
#[doc = r" and invalid IDs."]
pub fn plan_node_wallet_breach_close(
    network: Network,
    txid: Txid,
    timestamp: DateTime<Utc>,
    asset: AssetId,
    close: &NodeWalletClose,
    breach: &NodeWalletBreach,
) -> Result<NodeWalletBreachOutcome, String> {
    let taken: &[(OutPoint, u64)] = match breach {
        NodeWalletBreach::PeerRevoked => &[],
        NodeWalletBreach::LocalRevoked { taken } => taken,
    };
    if taken.iter().any(|(outpoint, _)| outpoint.txid != txid) {
        return Err("node-wallet breach legs are invalid".into());
    }
    let accounted_msats = sum_msats(
        taken
            .iter()
            .chain(&close.wallet_outputs)
            .chain(&close.claims),
    )?;
    let credited = NodeWalletClose {
        close_msats: match breach {
            NodeWalletBreach::PeerRevoked => close.close_msats,
            NodeWalletBreach::LocalRevoked { .. } => close.close_msats.max(accounted_msats),
        },
        ..close.clone()
    };
    let (mut legs, owned) = owned_close_legs(txid, asset, &credited, taken.len())?;
    let penalty_loss_msats = legs.outputs_as(
        ActivityKind::Channel(ChannelActivityKind::PenaltyLoss),
        legs.channel,
        "penalty-loss",
        taken,
        EntrySide::Debit,
        AccountRole::Counterparty,
    )?;
    let accounted = owned
        .checked_add(penalty_loss_msats)
        .ok_or("node-wallet breach amount overflow")?;
    let penalty_income_msats = accounted.saturating_sub(credited.close_msats);
    let close_cost_msats = credited
        .close_msats
        .checked_add(penalty_income_msats)
        .and_then(|balance| balance.checked_sub(accounted))
        .ok_or("node-wallet breach amount overflow")?;
    if penalty_income_msats > 0 {
        legs.push_as(
            ActivityKind::Channel(ChannelActivityKind::Penalty),
            legs.channel,
            "penalty-income",
            EntrySide::Credit,
            penalty_income_msats,
            AccountRole::Counterparty,
        )?;
    }
    if close_cost_msats > 0 {
        legs.push(
            legs.channel,
            "close-cost",
            EntrySide::Debit,
            close_cost_msats,
            AccountRole::Fee,
        )?;
    }
    Ok(NodeWalletBreachOutcome {
        plan: close_plan(network, txid, timestamp, legs)?,
        penalty_income_msats,
        penalty_loss_msats,
        close_cost_msats,
    })
}
