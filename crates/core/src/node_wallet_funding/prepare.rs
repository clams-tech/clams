#![doc = "Preparation of node-wallet channel funding from node-reported records."]
use bitcoin::hashes::Hash as _;
use clams_journal::channel::{ChannelId, NodeWalletFundingTime, plan_node_wallet_channel_funding};
use clams_ledger::AssetId;
use clams_source::{SourceProtocol, funding::FundingOpener};

use super::{
    dual::{DualTransactionInput, prepare_dual_transaction},
    record::{dual_contributions, identity, resolve_push, single_funder_contributions},
    transaction::{PrepareTransactionInput, PreparedTransaction, Reviewable, prepare_transaction},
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
    let identity = identity(input.network, input.native_record)?;
    let confirmation = input.confirmation;
    let review_result = |reason| ResultValue {
        identity: identity.clone(),
        confirmation,
        disposition: Disposition::NeedsReview(reason),
    };

    let validated = match validate_input(&input) {
        Ok(validated) => validated,
        Err(reason) => return Ok(review_result(reason)),
    };
    let push_msats = match resolve_push(input.native_record) {
        Ok(push_msats) => push_msats,
        Err(reason) => return Ok(review_result(reason)),
    };
    if validated
        .capacity_sats
        .checked_mul(1_000)
        .is_none_or(|capacity_msats| push_msats > capacity_msats)
    {
        return Ok(review_result(Review::Push(
            PushReview::PushExceedsCapacity {
                amount_msats: push_msats,
            },
        )));
    }

    let node_time =
        NodeWalletFundingTime::try_new(input.node_connection, confirmation.transaction_timestamp)?;
    let prepared = prepare_opening(
        input,
        &validated,
        (identity.channel_id.clone(), push_msats, node_time),
    )?;
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(reason) => return Ok(review_result(reason)),
    };
    let disposition = plan_node_wallet_channel_funding(
        &prepared.transaction,
        std::slice::from_ref(&prepared.channel),
        asset,
        node_time,
    )?;
    let disposition = Disposition::from(disposition);
    Ok(ResultValue {
        identity,
        confirmation,
        disposition,
    })
}

fn prepare_opening(
    input: Input<'_>,
    validated: &ValidatedInput,
    (channel_id, push_msats, node_time): (ChannelId, u64, NodeWalletFundingTime),
) -> Result<Reviewable<PreparedTransaction>, NodeWalletFundingError> {
    let Some((local_sats, remote_sats)) = validated.dual else {
        return prepare_transaction(PrepareTransactionInput {
            transaction: input.transaction,
            channel_id,
            funding_outpoint: validated.outpoint,
            capacity_sats: validated.capacity_sats,
            local_node: input.node_connection,
            local_onchain_wallet: input.local_onchain_wallet,
            peer: input.peer,
            local_initiator: validated.opener == FundingOpener::Local,
            push_msats,
            node_time,
        });
    };
    if push_msats != 0 || !matches!(input.peer, NodeWalletPeer::External) {
        return Ok(Err(Review::ContributionsUnsupported {
            local_sats: Some(local_sats),
            remote_sats: Some(remote_sats),
        }));
    }
    prepare_dual_transaction(DualTransactionInput {
        transaction: input.transaction,
        channel_id,
        funding_outpoint: validated.outpoint,
        capacity_sats: validated.capacity_sats,
        local_node: input.node_connection,
        local_onchain_wallet: input.local_onchain_wallet,
        contributions: (local_sats, remote_sats),
        node_time,
    })
}

struct ValidatedInput {
    outpoint: bitcoin::OutPoint,
    capacity_sats: u64,
    opener: FundingOpener,
    dual: Option<(u64, u64)>,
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
    Ok(ValidatedInput {
        outpoint,
        capacity_sats,
        opener,
        dual,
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
