#![doc = "Preparation of Core Lightning channel closes from node records."]
use bitcoin::{OutPoint, Txid};
use clams_journal::JournalPlan;
use clams_journal::channel::{
    ChannelId, NodeWalletBreach, NodeWalletClose, plan_node_wallet_breach_close,
    plan_node_wallet_close,
};
use clams_source::movements::{MovementAccount, NativeMovementRecord};

use crate::node_wallet_claims::NodeWalletClaims;

use super::prepare::{created_by, timestamp, wallet_spends};
use super::types::{CoreLnLifecycle, CoreLnLifecycleError, CoreLnLifecycleFacts, CoreLnReview};
use super::value::whole_sats;

type Outputs = Vec<(OutPoint, u64)>;

pub(super) fn prepare(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    close: &NativeMovementRecord,
    moves: &[&NativeMovementRecord],
) -> Result<CoreLnLifecycle, CoreLnLifecycleError> {
    let Some(chain) = close.chain() else {
        return Ok(CoreLnLifecycle::NeedsReview(
            CoreLnReview::CloseUnidentified,
        ));
    };
    let funding = chain.utxo();
    if !matches!(close.account(), MovementAccount::Channel(_))
        || !facts.channel_fundings.contains(&funding)
    {
        return Ok(CoreLnLifecycle::NeedsReview(
            CoreLnReview::CloseChannelUnknown { funding },
        ));
    }
    if wallet_spends(facts, moves, txid) {
        return Ok(CoreLnLifecycle::NeedsReview(
            CoreLnReview::WalletInputsUnsupported,
        ));
    }
    if let Some(vout) = ignored_output(txid, moves) {
        return Ok(CoreLnLifecycle::NeedsReview(CoreLnReview::OutputIgnored {
            vout,
        }));
    }
    let breach = match super::breach::classify(facts, txid, close, moves) {
        Some(Ok(breach)) => Some(breach),
        Some(Err(review)) => return Ok(CoreLnLifecycle::NeedsReview(review)),
        None => None,
    };
    let (wallet_outputs, claims) = owned_outputs(facts, txid, close, moves);
    if close.debit_msat() == 0 && wallet_outputs.is_empty() && claims.is_empty() {
        return Ok(CoreLnLifecycle::NotNodeActivity);
    }
    let channel = ChannelId::new(&format!("cln:{}:{funding}", facts.network))
        .map_err(|error| CoreLnLifecycleError::Plan(error.to_string()))?;
    let node_close = NodeWalletClose {
        channel,
        funding,
        owner: facts.node,
        close_msats: close
            .debit_msat()
            .checked_sub(fulfilled_msats(txid, moves))
            .ok_or(CoreLnLifecycleError::AmountOverflow)?,
        wallet_outputs,
        claims,
        peer_funded_claims: Vec::new(),
    };
    let plan = match &breach {
        None => plan_close(facts, txid, close, &node_close)?,
        Some(breach) => plan_breach(facts, txid, close, &node_close, breach)?,
    };
    Ok(CoreLnLifecycle::Planned {
        plan,
        claims: NodeWalletClaims {
            recognized: node_close.claims,
            consumed: Vec::new(),
        },
    })
}

fn plan_close(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    close: &NativeMovementRecord,
    node_close: &NodeWalletClose,
) -> Result<JournalPlan, CoreLnLifecycleError> {
    let outcome = plan_node_wallet_close(
        facts.network,
        txid,
        timestamp(close)?,
        facts.asset,
        node_close,
    )
    .map_err(CoreLnLifecycleError::Plan)?;
    Ok(outcome.plan)
}

fn plan_breach(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    close: &NativeMovementRecord,
    node_close: &NodeWalletClose,
    breach: &NodeWalletBreach,
) -> Result<JournalPlan, CoreLnLifecycleError> {
    let outcome = plan_node_wallet_breach_close(
        facts.network,
        txid,
        timestamp(close)?,
        facts.asset,
        node_close,
        breach,
    )
    .map_err(CoreLnLifecycleError::Plan)?;
    Ok(outcome.plan)
}

#[doc = r" Wallet deposits and channel claims the close creates, each at the value the"]
#[doc = r" node's movement reports. The close spends only the funding output, so every"]
#[doc = r" wallet deposit it creates is channel value delivered, whether or not the"]
#[doc = r" node names an originating account (Core Lightning records none for a"]
#[doc = r" mutual close)."]
fn owned_outputs(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    close: &NativeMovementRecord,
    moves: &[&NativeMovementRecord],
) -> (Outputs, Outputs) {
    let mut outputs = Vec::new();
    let mut claims = Vec::new();
    let mut pending = facts.delayed_return.filter(|point| point.txid == txid);
    for record in moves
        .iter()
        .copied()
        .filter(|record| created_by(record, txid))
    {
        let Some(chain) = record.chain() else {
            continue;
        };
        let point = chain.utxo();
        if pending == Some(point) {
            pending = None;
        }
        let Some(sats) = whole_sats(record.credit_msat()) else {
            continue;
        };
        match record.account() {
            MovementAccount::Wallet => outputs.push((point, sats)),
            account if account == close.account() => claims.push((point, sats)),
            MovementAccount::Channel(_)
            | MovementAccount::External
            | MovementAccount::Unknown(_) => {}
        }
    }
    if let Some(point) = pending
        && let Ok(index) = usize::try_from(point.vout)
        && let Some(output) = facts.transaction.output.get(index)
    {
        claims.push((point, output.value.to_sat()));
    }
    (outputs, claims)
}

#[doc = r" Value of this side's offered HTLCs the peer fulfilled on chain. Core Lightning"]
#[doc = r" includes it in the `channel_close` debit but reports it only as an external"]
#[doc = r" `htlc_fulfill` row; the payment's own settlement already removed it from the"]
#[doc = r" channel balance, so it is neither delivered value nor a close cost."]
fn fulfilled_msats(txid: Txid, moves: &[&NativeMovementRecord]) -> u64 {
    moves
        .iter()
        .filter(|record| {
            created_by(record, txid)
                && record.account() == &MovementAccount::External
                && record.primary_tag() == "htlc_fulfill"
        })
        .fold(0_u64, |total, record| {
            total.saturating_add(record.credit_msat())
        })
}

#[doc = r" The first output of the close the node tagged `ignored`: it names no owner for"]
#[doc = r" that value, so the close cannot say where the balance went."]
fn ignored_output(txid: Txid, moves: &[&NativeMovementRecord]) -> Option<u32> {
    moves
        .iter()
        .filter(|record| created_by(record, txid) && record.primary_tag() == "ignored")
        .filter_map(|record| record.chain().map(|chain| chain.utxo().vout))
        .min()
}
