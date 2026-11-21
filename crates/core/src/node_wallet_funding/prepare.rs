#![doc = "Preparation of node-wallet channel funding from node-reported records."]
use bitcoin::hashes::Hash as _;
use clams_journal::channel::{NodeWalletFundingTime, plan_node_wallet_channel_funding};
use clams_ledger::AssetId;
use clams_source::{SourceProtocol, funding::FundingOpener};

use super::{
    dual::{DualTransactionInput, prepare_dual_transaction},
    record::{dual_contributions, identity, resolve_push, single_funder_contributions},
    roles::Funders,
    transaction::{channel_parties, funding_channel, prepare_transaction},
    types::{
        NodeReportedConfirmation, NodeWalletFundingDisposition as Disposition,
        NodeWalletFundingError, NodeWalletFundingInput as Input,
        NodeWalletFundingResult as ResultValue, NodeWalletFundingReviewReason as Review,
        NodeWalletPeer, NodeWalletPushReview as PushReview,
    },
};

#[doc = r" Prepares one historical LND or Core Lightning channel opening from"]
#[doc = r" node-wallet facts."]
#[doc = r""]
#[doc = r" This function takes the node's channel record as reported: one"]
#[doc = r" node-reported initiator, explicit peer scope, and an exact unconfirmed"]
#[doc = r" funding transaction. LND's whole-satoshi push is taken as exact. Core Lightning"]
#[doc = r" must report exact single-funder contributions matching its initiator; its"]
#[doc = r" exact push moves from the funder to the peer. A closed-channel record without"]
#[doc = r" contributions may instead carry the node's channel-open movement, which must"]
#[doc = r" equal the single funder's local share."]
#[doc = r""]
#[doc = r" The transaction's source and parent values must already be reconciled and"]
#[doc = r" bounded by the caller. Node inclusion authority is carried separately from"]
#[doc = r" generic Bitcoin confirmation facts and is retained in the result."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns an error for invalid channel facts, exact arithmetic overflow, or"]
#[doc = r" deterministic journal identity failure. Incomplete or unsupported evidence"]
#[doc = r" is returned as a typed review disposition."]
pub fn prepare_node_wallet_funding(
    input: Input<'_>,
    asset: AssetId,
) -> Result<ResultValue, NodeWalletFundingError> {
    prepare_node_wallet_funding_group(input, &[], asset)
}

#[doc = "Additional channels opened in the same transaction by the same funding wallet."]
pub type FundingSibling<'a> = (
    &'a clams_source::funding::NativeFundingRecord,
    NodeWalletPeer,
    Option<u64>,
);

#[doc = "Plans the transaction once across every reported funding outpoint, with one mining fee."]
#[doc = "# Errors"]
#[doc = "Returns a funding error for invalid amounts or journal identities."]
pub fn prepare_node_wallet_funding_group<'a>(
    mut input: Input<'a>,
    siblings: &[FundingSibling<'a>],
    asset: AssetId,
) -> Result<ResultValue, NodeWalletFundingError> {
    let first = identity(input.network, input.native_record)?;
    let confirmation = input.confirmation;
    let result = |disposition| ResultValue {
        identity: first.clone(),
        confirmation,
        disposition,
    };
    let review = |reason| result(Disposition::NeedsReview(reason));
    let mut channels = Vec::new();
    let mut funders = None;
    let members = std::iter::once((input.native_record, input.peer, input.open_movement_msats))
        .chain(siblings.iter().copied());
    for (record, peer, movement) in members {
        input.native_record = record;
        input.peer = peer;
        input.open_movement_msats = movement;
        let facts = match validate_input(&input) {
            Ok(facts) => facts,
            Err(reason) => return Ok(review(reason)),
        };
        let push = facts.push_msats;
        let time = NodeWalletFundingTime::try_new(
            input.node_connection,
            confirmation.transaction_timestamp,
        )?;
        let id = identity(input.network, record)?.channel_id;
        if let Some((local, remote)) = facts.dual {
            if !siblings.is_empty() || push != 0 || !matches!(peer, NodeWalletPeer::External) {
                return Ok(review(Review::ContributionsUnsupported {
                    local_sats: Some(local),
                    remote_sats: Some(remote),
                }));
            }
            let prepared = match prepare_dual_transaction(DualTransactionInput {
                transaction: input.transaction,
                channel_id: id,
                funding_outpoint: facts.outpoint,
                capacity_sats: facts.capacity_sats,
                local_node: input.node_connection,
                local_onchain_wallet: input.local_onchain_wallet,
                contributions: (local, remote),
                node_time: time,
            })? {
                Ok(prepared) => prepared,
                Err(reason) => return Ok(review(reason)),
            };
            return Ok(result(
                plan_node_wallet_channel_funding(
                    &prepared.transaction,
                    &[prepared.channel],
                    asset,
                    time,
                )?
                .into(),
            ));
        }
        let (local, remote, peer_wallet) =
            channel_parties(input.node_connection, input.local_onchain_wallet, peer);
        let initiator = facts.opener == FundingOpener::Local;
        let payer = Funders::from_wallet(if initiator {
            Some(input.local_onchain_wallet)
        } else {
            peer_wallet
        });
        if funders
            .replace(payer)
            .is_some_and(|previous| previous != payer)
        {
            return Ok(review(Review::OpenerMismatch));
        }
        channels.push(funding_channel(
            id,
            facts.outpoint,
            facts.capacity_sats,
            (local, remote),
            (initiator, push),
        )?);
    }
    let time =
        NodeWalletFundingTime::try_new(input.node_connection, confirmation.transaction_timestamp)?;
    let Some(payer) = funders else {
        return Ok(review(Review::InitiatorUnavailable));
    };
    let transaction = match prepare_transaction(input.transaction, &channels, payer, time)? {
        Ok(transaction) => transaction,
        Err(reason) => return Ok(review(reason)),
    };
    Ok(result(
        plan_node_wallet_channel_funding(&transaction, &channels, asset, time)?.into(),
    ))
}

struct ValidatedInput {
    outpoint: bitcoin::OutPoint,
    capacity_sats: u64,
    opener: FundingOpener,
    dual: Option<(u64, u64)>,
    push_msats: u64,
}

fn validate_input(input: &Input<'_>) -> Result<ValidatedInput, Review> {
    if !matches!(
        input.native_record.protocol(),
        SourceProtocol::Lnd | SourceProtocol::Cln
    ) {
        return Err(Review::UnsupportedProtocol);
    }
    if input.transaction.confirmation().is_some() {
        return Err(Review::GenericConfirmationPresent);
    }
    if !positive_confirmation(input.confirmation) {
        return Err(Review::InvalidNodeConfirmation);
    }

    let outpoint = input.native_record.outpoint();
    if outpoint.txid != input.transaction.txid() {
        return Err(Review::FundingOutputMissing);
    }
    let Some(capacity_sats) = input
        .transaction
        .outputs()
        .iter()
        .find(|output| output.vout() == outpoint.vout)
        .map(clams_journal::bitcoin::OutputFact::amount_sats)
    else {
        return Err(Review::FundingOutputMissing);
    };
    let Some(opener) = input.native_record.opener() else {
        return Err(Review::InitiatorUnavailable);
    };
    let dual = (input.native_record.protocol() == SourceProtocol::Cln)
        .then(|| dual_contributions(input.native_record, capacity_sats))
        .flatten();
    if input.native_record.protocol() == SourceProtocol::Cln && dual.is_none() {
        single_funder_contributions(
            input.native_record,
            opener,
            capacity_sats,
            input.open_movement_msats,
        )?;
    }
    if !input
        .transaction
        .ownership_scope()
        .contains(input.local_onchain_wallet)
    {
        return Err(Review::WalletOutsideEvidenceScope {
            connection: input.local_onchain_wallet,
        });
    }
    if let NodeWalletPeer::Owned { onchain_wallet, .. } = input.peer
        && !input.transaction.ownership_scope().contains(onchain_wallet)
    {
        return Err(Review::WalletOutsideEvidenceScope {
            connection: onchain_wallet,
        });
    }
    let push_msats = resolve_push(input.native_record)?;
    if capacity_sats
        .checked_mul(1000)
        .is_none_or(|capacity| push_msats > capacity)
    {
        return Err(Review::Push(PushReview::PushExceedsCapacity {
            amount_msats: push_msats,
        }));
    }
    Ok(ValidatedInput {
        outpoint,
        capacity_sats,
        opener,
        dual,
        push_msats,
    })
}

fn positive_confirmation(confirmation: NodeReportedConfirmation) -> bool {
    confirmation.confirmation_count > 0
        && confirmation.block_height > 0
        && confirmation
            .block_hash
            .is_none_or(|hash| hash.to_byte_array() != [0; 32])
        && confirmation.transaction_timestamp.timestamp() > 0
}
