#![doc = "Preparation of dual-funded node-wallet channel transactions."]
use clams_journal::{
    bitcoin::{Ownership, ResolvedBitcoinTransaction},
    channel::{
        ChannelId, ChannelParty, ChannelTransaction, FeeAllocation, FeeSource, FeeTreatment,
        FundingChannel, FundingParty, NodeWalletFundingTime, PartySide,
    },
};
use clams_ledger::ConnectionId;

use super::roles::{Funders, resolve_inputs, resolve_outputs};
use super::transaction::{PreparedTransaction, Reviewable};
use super::types::{
    NodeWalletFundingError, NodeWalletFundingReviewReason as Review,
    NodeWalletTransactionReview as TransactionReview,
};

#[doc = r" One Core Lightning opening this wallet and an external peer funded."]
pub(super) struct DualTransactionInput {
    pub(super) transaction: ResolvedBitcoinTransaction,
    pub(super) channel_id: ChannelId,
    pub(super) funding_outpoint: bitcoin::OutPoint,
    pub(super) capacity_sats: u64,
    pub(super) local_node: ConnectionId,
    pub(super) local_onchain_wallet: ConnectionId,
    pub(super) contributions: (u64, u64),
    pub(super) node_time: NodeWalletFundingTime,
}

#[doc = r" Prepares a dual-funded opening. This wallet's fee share is its inputs less"]
#[doc = r" its change and contribution; the peer pays the rest of the miner fee."]
pub(super) fn prepare_dual_transaction(
    input: DualTransactionInput,
) -> Result<Reviewable<PreparedTransaction>, NodeWalletFundingError> {
    let DualTransactionInput {
        transaction,
        channel_id,
        funding_outpoint,
        capacity_sats,
        local_node,
        local_onchain_wallet: wallet,
        contributions: (local_sats, remote_sats),
        node_time,
    } = input;
    let funders = Funders::Both(wallet);
    let (input_total, inputs) = match resolve_inputs(&transaction, funders)? {
        Ok(resolved) => resolved,
        Err(reason) => return Ok(Err(reason)),
    };
    let (output_total, outputs) = match resolve_outputs(
        &transaction,
        &[(funding_outpoint.vout, channel_id.clone())].into(),
        funders,
    )? {
        Ok(resolved) => resolved,
        Err(reason) => return Ok(Err(reason)),
    };
    let Some(fee_sats) = input_total.checked_sub(output_total) else {
        return Ok(Err(Review::Transaction(
            TransactionReview::TransactionValueMismatch,
        )));
    };
    let (owned_in, owned_out) = match owned_values(&transaction, wallet, funding_outpoint)? {
        Ok(values) => values,
        Err(reason) => return Ok(Err(reason)),
    };
    let Some((own_fee, peer_fee)) = owned_in
        .checked_sub(owned_out)
        .and_then(|net| net.checked_sub(local_sats))
        .and_then(|own_fee| Some((own_fee, fee_sats.checked_sub(own_fee)?)))
    else {
        return Ok(Err(Review::Transaction(
            TransactionReview::DualFundedFeeShareInvalid,
        )));
    };
    let fees = [
        (FeeSource::Wallet(wallet), own_fee),
        (FeeSource::External, peer_fee),
    ]
    .into_iter()
    .filter(|(_, sats)| *sats > 0)
    .map(|(source, sats)| {
        Ok(FeeAllocation {
            source,
            treatment: FeeTreatment::Mining,
            amount_msats: msats(sats)?,
        })
    })
    .collect::<Result<Vec<_>, NodeWalletFundingError>>()?;
    let party = |side, party, contribution_sats| -> Result<FundingParty, NodeWalletFundingError> {
        Ok(FundingParty {
            side,
            party,
            contribution_sats,
            opening_balance_msats: msats(contribution_sats)?,
        })
    };
    let channel = FundingChannel {
        channel_id,
        funding_outpoint,
        capacity_sats,
        parties: vec![
            party(
                PartySide::A,
                ChannelParty::Owned {
                    lightning_wallet: local_node,
                    onchain_wallet: wallet,
                },
                local_sats,
            )?,
            party(PartySide::B, ChannelParty::External, remote_sats)?,
        ],
        pushes: Vec::new(),
    };
    let transaction = ChannelTransaction::try_new_node_wallet_dual_funding(
        transaction,
        inputs,
        outputs,
        fees,
        node_time,
        wallet,
    )?;
    Ok(Ok(PreparedTransaction {
        transaction,
        channel,
    }))
}

fn msats(sats: u64) -> Result<u64, NodeWalletFundingError> {
    sats.checked_mul(1_000)
        .ok_or(NodeWalletFundingError::AmountOverflow)
}

fn owned_values(
    transaction: &ResolvedBitcoinTransaction,
    wallet: ConnectionId,
    funding_outpoint: bitcoin::OutPoint,
) -> Result<Reviewable<(u64, u64)>, NodeWalletFundingError> {
    let owned = Ownership::Owned(wallet);
    let mut inputs = 0_u64;
    for input in transaction
        .inputs()
        .iter()
        .filter(|input| input.ownership() == owned)
    {
        let Some(amount_sats) = input.amount_sats() else {
            return Ok(Err(Review::Transaction(
                TransactionReview::MissingInputAmount {
                    previous_output: input.previous_output(),
                },
            )));
        };
        inputs = inputs
            .checked_add(amount_sats)
            .ok_or(NodeWalletFundingError::AmountOverflow)?;
    }
    let outputs = transaction
        .outputs()
        .iter()
        .filter(|output| output.ownership() == owned && output.vout() != funding_outpoint.vout)
        .map(clams_journal::bitcoin::OutputFact::amount_sats)
        .try_fold(0_u64, u64::checked_add)
        .ok_or(NodeWalletFundingError::AmountOverflow)?;
    Ok(Ok((inputs, outputs)))
}
