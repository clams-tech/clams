#![doc = "Preparation of the funding transaction for node-wallet funding."]
use clams_journal::{
    bitcoin::ResolvedBitcoinTransaction,
    channel::{
        ChannelId, ChannelParty, ChannelTransaction, FundingChannel, FundingParty,
        NodeWalletFundingTime, OpeningPush, PartySide, PushTreatment,
    },
};
use clams_ledger::ConnectionId;

use super::roles::{Funders, fee_allocations, resolve_inputs, resolve_outputs};
use super::types::{
    NodeWalletFundingError, NodeWalletFundingReviewReason, NodeWalletPeer,
    NodeWalletTransactionReview as TransactionReview,
};

pub(super) struct PreparedTransaction {
    pub(super) transaction: ChannelTransaction,
    pub(super) channel: FundingChannel,
}

pub(super) struct PrepareTransactionInput {
    pub(super) transaction: ResolvedBitcoinTransaction,
    pub(super) channel_id: ChannelId,
    pub(super) funding_outpoint: bitcoin::OutPoint,
    pub(super) capacity_sats: u64,
    pub(super) local_node: ConnectionId,
    pub(super) local_onchain_wallet: ConnectionId,
    pub(super) peer: NodeWalletPeer,
    pub(super) local_initiator: bool,
    pub(super) push_msats: u64,
    pub(super) node_time: NodeWalletFundingTime,
}

pub(super) type Reviewable<T> = Result<T, NodeWalletFundingReviewReason>;

pub(super) fn prepare_transaction(
    input: PrepareTransactionInput,
) -> Result<Reviewable<PreparedTransaction>, NodeWalletFundingError> {
    let PrepareTransactionInput {
        transaction,
        channel_id,
        funding_outpoint,
        capacity_sats,
        local_node,
        local_onchain_wallet,
        peer,
        local_initiator,
        push_msats,
        node_time,
    } = input;
    let (local_party, remote_party, remote_onchain_wallet) =
        channel_parties(local_node, local_onchain_wallet, peer);
    let funders = Funders::from_wallet(if local_initiator {
        Some(local_onchain_wallet)
    } else {
        remote_onchain_wallet
    });
    let (input_total, inputs) = match resolve_inputs(&transaction, funders)? {
        Ok(resolved) => resolved,
        Err(reason) => return Ok(Err(reason)),
    };
    let (output_total, outputs) =
        match resolve_outputs(&transaction, funding_outpoint, &channel_id, funders)? {
            Ok(resolved) => resolved,
            Err(reason) => return Ok(Err(reason)),
        };
    let Some(fee_total) = input_total.checked_sub(output_total) else {
        return Ok(Err(NodeWalletFundingReviewReason::Transaction(
            TransactionReview::TransactionValueMismatch,
        )));
    };
    let fees = fee_allocations(fee_total, funders)?;
    let channel = funding_channel(
        channel_id,
        funding_outpoint,
        capacity_sats,
        (local_party, remote_party),
        (local_initiator, push_msats),
    )?;
    let transaction = ChannelTransaction::try_new_node_wallet_funding(
        transaction,
        inputs,
        outputs,
        fees,
        node_time,
        funders.wallet(),
    )?;
    Ok(Ok(PreparedTransaction {
        transaction,
        channel,
    }))
}

pub(super) const fn channel_parties(
    local_node: ConnectionId,
    local_onchain_wallet: ConnectionId,
    peer: NodeWalletPeer,
) -> (ChannelParty, ChannelParty, Option<ConnectionId>) {
    let local_party = ChannelParty::Owned {
        lightning_wallet: local_node,
        onchain_wallet: local_onchain_wallet,
    };
    let (remote_party, remote_onchain_wallet) = match peer {
        NodeWalletPeer::External => (ChannelParty::External, None),
        NodeWalletPeer::Owned {
            lightning_wallet,
            onchain_wallet,
        } => (
            ChannelParty::Owned {
                lightning_wallet,
                onchain_wallet,
            },
            Some(onchain_wallet),
        ),
    };
    (local_party, remote_party, remote_onchain_wallet)
}

pub(super) fn funding_channel(
    channel_id: ChannelId,
    funding_outpoint: bitcoin::OutPoint,
    capacity_sats: u64,
    (local_party, remote_party): (ChannelParty, ChannelParty),
    (local_initiator, push_msats): (bool, u64),
) -> Result<FundingChannel, NodeWalletFundingError> {
    let funder_balance_msats = capacity_sats
        .checked_mul(1_000)
        .and_then(|capacity| capacity.checked_sub(push_msats))
        .ok_or(NodeWalletFundingError::AmountOverflow)?;
    let (funder, peer) = if local_initiator {
        (PartySide::A, PartySide::B)
    } else {
        (PartySide::B, PartySide::A)
    };
    let party = |side: PartySide, party: ChannelParty| FundingParty {
        side,
        party,
        contribution_sats: if side == funder { capacity_sats } else { 0 },
        opening_balance_msats: if side == funder {
            funder_balance_msats
        } else {
            push_msats
        },
    };
    Ok(FundingChannel {
        channel_id,
        funding_outpoint,
        capacity_sats,
        parties: vec![
            party(PartySide::A, local_party),
            party(PartySide::B, remote_party),
        ],
        pushes: (push_msats > 0)
            .then_some(OpeningPush {
                from: funder,
                to: peer,
                amount_msats: push_msats,
                treatment: PushTreatment::Counterparty,
            })
            .into_iter()
            .collect(),
    })
}
