#![doc = "Outcomes of Bitcoin archive: ordinary, closing and funding journals and their review reasons."]

use crate::ProjectionError;
use bitcoin::hex::FromHex as _;
use clams_journal::JournalOrigin;

mod closing;
mod funding;
mod lifecycle;
mod ordinary;
mod reason;
mod review;
mod specialized;

pub(in crate::projection) use crate::projection::issue_detail::RetainedBitcoinOutcome as BitcoinOutcome;
pub(super) use crate::projection::issue_detail::origin_key;

mod materialize;
pub(in crate::projection) use materialize::{SpecializedOutcome, lifecycle_outcome};

mod stable;
pub(in crate::projection) use ordinary::{Planned, plan_ordinary};
pub(in crate::projection) use specialized::settle;
pub(in crate::projection) use stable::unit_issue;

#[doc = "Canonical source identity shared by Bitcoin projection and bound peg reporting."]
pub(crate) fn origin(
    network: bitcoin::Network,
    txid: &str,
) -> Result<JournalOrigin, ProjectionError> {
    let network = match network {
        bitcoin::Network::Bitcoin => clams_source::BitcoinNetwork::Bitcoin,
        bitcoin::Network::Testnet => clams_source::BitcoinNetwork::Testnet,
        bitcoin::Network::Signet => clams_source::BitcoinNetwork::Signet,
        bitcoin::Network::Regtest => clams_source::BitcoinNetwork::Regtest,
        bitcoin::Network::Testnet4 => clams_source::BitcoinNetwork::Testnet4,
    };
    let bytes = <[u8; 32]>::from_hex(txid).map_err(ProjectionError::invalid_because(
        "invalid canonical Bitcoin transaction identity",
    ))?;
    let entity = clams_source::onchain_transaction_id(network, bytes).map_err(
        ProjectionError::invalid_because("invalid canonical Bitcoin source identity"),
    )?;
    JournalOrigin::new(
        entity.as_str(),
        clams_source::EntityKind::OnchainTransaction.as_str(),
    )
    .map_err(ProjectionError::invalid_because(
        "invalid Bitcoin journal origin",
    ))
}

