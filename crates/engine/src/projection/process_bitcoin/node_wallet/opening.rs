#![doc = "Node-wallet channel opening: prepares the channels an LND node reports funded by a transaction."]

mod helpers;
mod preparation;

use crate::ProjectionError;
use bitcoin::Txid;

use super::{
    NodeWalletOutcome, Owner,
    common::{channel_supports, configured_lnd, review_outcome},
};
use helpers::{ChannelSelection, select_channel_candidates};
pub(in crate::projection::process_bitcoin::node_wallet) use helpers::{
    funding_rules, node_confirmation,
};

#[doc = r" Prepares the channels the LND node `source` reports funded by this transaction,"]
#[doc = r" or `None` when it reports none."]
pub(super) fn prepare(owner: &Owner<'_>) -> Result<Option<NodeWalletOutcome>, ProjectionError> {
    let Owner {
        group,
        txid: txid_text,
        source,
        nodes,
        options,
        asset,
    } = *owner;
    let Some(lnd) = configured_lnd(source) else {
        return Ok(None);
    };
    let Ok(txid) = txid_text.parse::<Txid>() else {
        return Ok(None);
    };
    match channel_supports(group, lnd, txid) {
        Ok(rows) if rows.is_empty() => return Ok(None),
        Ok(_) => {}
        Err(reason) => {
            return review_outcome(
                "funding",
                "invalid_channel_record",
                serde_json::json!({"reason": reason}),
            )
            .map(Some);
        }
    }
    let candidates = match select_channel_candidates(group, lnd, txid)? {
        ChannelSelection::NotCandidate => return Ok(None),
        ChannelSelection::Review(outcome) => return Ok(Some(outcome)),
        ChannelSelection::Selected(candidates) => candidates,
    };
    let request = preparation::OpeningRequest {
        group,
        source,
        nodes,
        lnd,
        txid,
        txid_text,
        options,
        asset,
    };
    preparation::prepare_selected(&request, &candidates).map(Some)
}
