#![doc = "Origin and funding channel identity of a Bitcoin transaction."]
use bitcoin::hashes::Hash;
use clams_journal::{
    JournalOrigin, JournalOriginError,
    channel::{ChannelId, ChannelIdError},
};
use clams_source::{BitcoinNetwork, EntityKind, IdentityError, onchain_transaction_id};

#[doc = r" Builds the canonical whole-transaction journal origin for one Bitcoin transaction."]
#[doc = r""]
#[doc = r" The canonical namespace keeps `Testnet4` distinct from legacy `Testnet`. The error type"]
#[doc = r" is the caller's own failure enum, which must carry both identity-construction sources."]
pub(crate) fn transaction_origin<E>(
    network: bitcoin::Network,
    txid: bitcoin::Txid,
) -> Result<JournalOrigin, E>
where
    E: From<IdentityError> + From<JournalOriginError>,
{
    let network = match network {
        bitcoin::Network::Bitcoin => BitcoinNetwork::Bitcoin,
        bitcoin::Network::Testnet => BitcoinNetwork::Testnet,
        bitcoin::Network::Signet => BitcoinNetwork::Signet,
        bitcoin::Network::Regtest => BitcoinNetwork::Regtest,
        bitcoin::Network::Testnet4 => BitcoinNetwork::Testnet4,
    };
    let mut bytes = txid.to_byte_array();
    bytes.reverse();
    let entity = onchain_transaction_id(network, bytes)?;
    Ok(JournalOrigin::new(
        entity.as_str(),
        EntityKind::OnchainTransaction.as_str(),
    )?)
}

#[doc = r" Derives the channel identity from the network and the channel funding outpoint."]
pub(crate) fn funding_channel_id(
    network: impl std::fmt::Display,
    funding_outpoint: impl std::fmt::Display,
) -> Result<ChannelId, ChannelIdError> {
    ChannelId::new(&format!("{network}:{funding_outpoint}"))
}

