#![doc = "Fetches transactions by id from an Esplora client with the provider's status of each."]

use bitcoin::{Txid, hashes::Hash as _};
use clams_esplora::Client;
use clams_storage_sqlite::ChainHeader;

use super::{error::EsploraSyncError, rpc::Rpc};
use crate::connections::chain_sync::{Found, prevouts};

#[doc = "Fetches `txids` from one Esplora client: the bytes and the provider's status of each."]
#[doc = ""]
#[doc = "A transaction the provider lists as confirmed comes back with its height, block hash and time."]
pub(crate) fn lookup_transactions(
    client: &Client,
    max_response_bytes: usize,
    in_flight: usize,
    txids: &[Txid],
) -> Result<Vec<Found>, EsploraSyncError> {
    let rpc = Rpc::new(client, max_response_bytes, in_flight);
    let fetched = rpc.transactions(txids)?;
    let details = rpc.details(txids)?;
    fetched
        .into_iter()
        .zip(details)
        .map(|(transaction, detail)| {
            let status = detail.status;
            let block = if status.confirmed {
                let (Some(height), Some(hash), Some(time)) =
                    (status.block_height, status.block_hash, status.block_time)
                else {
                    return Err(EsploraSyncError::MissingCoordinates);
                };
                Some(ChainHeader {
                    height,
                    hash: hash.to_byte_array(),
                    time: u32::try_from(time)?,
                    header: None,
                })
            } else {
                None
            };
            Ok(Found {
                txid: transaction.txid,
                bytes: transaction.bytes,
                block,
                spent: prevouts(detail.spent_outputs),
            })
        })
        .collect()
}
