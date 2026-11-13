#![doc = "Identity and contribution records for node-wallet funding."]
use bitcoin::Network;
use clams_journal::channel::ChannelId;
use clams_source::{
    SourceProtocol,
    funding::{FundingOpener, NativeFundingPush, NativeFundingRecord},
};

use super::types::{
    NodeWalletFundingError, NodeWalletFundingIdentity as Identity,
    NodeWalletFundingReviewReason as Review, NodeWalletPushReview as PushReview,
};

pub(super) fn identity(
    network: Network,
    record: &NativeFundingRecord,
) -> Result<Identity, NodeWalletFundingError> {
    let outpoint = record.outpoint();
    Ok(Identity {
        network,
        txid: outpoint.txid,
        funding_outpoint: outpoint,
        channel_id: ChannelId::new(&format!(
            "{}:{}:{outpoint}",
            channel_namespace(record.protocol()),
            network
        ))?,
    })
}

const fn channel_namespace(protocol: SourceProtocol) -> &'static str {
    match protocol {
        SourceProtocol::Cln => "cln",
        SourceProtocol::Lnd => "lnd",
        SourceProtocol::Nwc => "nwc",
        SourceProtocol::Phoenixd => "phoenixd",
    }
}

#[doc = r" Whether the single-funder contributions come from the open movement."]
pub(super) fn single_funder_contributions(
    record: &NativeFundingRecord,
    opener: FundingOpener,
    capacity_sats: u64,
    open_movement_msats: Option<u64>,
) -> Result<bool, Review> {
    let expected = match opener {
        FundingOpener::Local => (Some(capacity_sats), Some(0)),
        FundingOpener::Remote => (Some(0), Some(capacity_sats)),
    };
    let reported = (
        record.local_contribution_sat(),
        record.remote_contribution_sat(),
    );
    if reported == (None, None)
        && open_movement_msats.is_some()
        && open_movement_msats == expected.0.and_then(|sats| sats.checked_mul(1000))
    {
        return Ok(true);
    }
    if reported == expected {
        Ok(false)
    } else {
        Err(Review::ContributionsUnsupported {
            local_sats: reported.0,
            remote_sats: reported.1,
        })
    }
}

#[doc = r" The exact local and remote contributions of an opening both sides"]
#[doc = r" funded, when the node reports them and they make up the capacity."]
pub(super) fn dual_contributions(
    record: &NativeFundingRecord,
    capacity_sats: u64,
) -> Option<(u64, u64)> {
    match (
        record.local_contribution_sat(),
        record.remote_contribution_sat(),
    ) {
        (Some(local), Some(remote))
            if local > 0 && remote > 0 && local.checked_add(remote) == Some(capacity_sats) =>
        {
            Some((local, remote))
        }
        (Some(_) | None, Some(_) | None) => None,
    }
}

#[doc = r" The opening push in millisatoshis as the node reports it: LND's"]
#[doc = r" whole-satoshi push is taken as exact (the opener sets it in satoshis). An absent push is"]
#[doc = r" zero: LND reports none once a channel has closed that the archive did not see open, and a Core"]
#[doc = r" Lightning record without `pushed_msat` reports no push, its closed-channel path tying the"]
#[doc = r" funder's share to the channel-open movement instead."]
pub(super) fn resolve_push(record: &NativeFundingRecord) -> Result<u64, Review> {
    match record.push() {
        Some(NativeFundingPush::TruncatedSat(amount_sats)) => {
            amount_sats
                .checked_mul(1_000)
                .ok_or(Review::Push(PushReview::PushExceedsCapacity {
                    amount_msats: u64::MAX,
                }))
        }
        Some(NativeFundingPush::ExactMsat(amount_msats)) => Ok(amount_msats),
        None => Ok(0),
    }
}
