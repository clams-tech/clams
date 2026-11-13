#![doc = r" In-memory claim receipts: the channel outputs earlier accepted journals recognized, until a later spend consumes them."]

use std::collections::HashMap;

use clams_core::node_wallet_claims::NodeWalletClaims;

use crate::ProjectionError;

struct Receipt {
    channel_id: String,
    owner: String,
    amount_sats: u64,
    consumed: bool,
}

#[doc = r" Claim receipts of one Bitcoin network, in the order its transactions are planned."]
#[derive(Default)]
pub(in crate::projection::process_bitcoin) struct Claims {
    receipts: HashMap<String, Receipt>,
}

impl Claims {
    fn available(&self, outpoint: &str) -> Option<&Receipt> {
        self.receipts
            .get(outpoint)
            .filter(|receipt| !receipt.consumed)
    }
}

#[doc = r" The first claim this spend consumes that no accepted journal recognized for"]
#[doc = r" this node at its exact value, if any."]
pub(super) fn unrecognized(
    claims: &Claims,
    spent: &NodeWalletClaims,
    owner: &str,
) -> Option<String> {
    spent.consumed.iter().find_map(|(outpoint, sats)| {
        let text = outpoint.to_string();
        let recognized = claims
            .available(&text)
            .is_some_and(|receipt| receipt.owner == owner && receipt.amount_sats == *sats);
        (!recognized).then_some(text)
    })
}

#[doc = r" Consumes the spent claims and recognizes the created ones once the journal"]
#[doc = r" that books them has been accepted. A continuation keeps the lineage of the"]
#[doc = r" claim it continues; a close's claims take the close journal as lineage."]
pub(super) fn settle(
    claims: &mut Claims,
    spent: &NodeWalletClaims,
    owner: &str,
    lineage: &str,
) -> Result<(), ProjectionError> {
    let mut inherited = None;
    for (outpoint, _) in &spent.consumed {
        let text = outpoint.to_string();
        let Some(receipt) = claims
            .receipts
            .get_mut(&text)
            .filter(|receipt| !receipt.consumed)
        else {
            return Err(ProjectionError::InvalidRequest(
                "claim was not recognized or already consumed",
            ));
        };
        if inherited.is_none() {
            inherited = Some(receipt.channel_id.clone());
        }
        receipt.consumed = true;
    }
    let channel_id = inherited.unwrap_or_else(|| lineage.to_owned());
    for (outpoint, sats) in &spent.recognized {
        claims.receipts.insert(
            outpoint.to_string(),
            Receipt {
                channel_id: channel_id.clone(),
                owner: owner.to_owned(),
                amount_sats: *sats,
                consumed: false,
            },
        );
    }
    Ok(())
}
