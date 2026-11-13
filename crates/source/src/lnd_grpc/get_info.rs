#![doc = r" `GetInfoResponse` envelope decoding and node assertion checks."]

use super::model::DecodeError;
use super::scan::{ScanError, scan};
use crate::Cause;
use crate::lnd_rest::NodeInfo;
use bitcoin::Network;
use lnd_rs::proto::lnrpc::GetInfoResponse;
use prost::Message;

#[doc = r" `GetInfoResponse` non-repeated fields."]
const GET_INFO_SCALARS: &[u32] = &[1, 2, 3, 4, 5, 6, 8, 9, 10, 13, 14, 15, 17, 18, 20, 21, 22];
#[doc = r" `Chain` non-repeated fields."]
#[doc = r" Deprecated `Chain.chain` field number in the pinned LND schema."]
const CHAIN_CHAIN_FIELD: u32 = 1;
const CHAIN_SCALARS: &[u32] = &[CHAIN_CHAIN_FIELD, 2];
#[doc = r" `GetInfoResponse.chains` field number."]
const GET_INFO_CHAINS: u32 = 16;

#[doc = r" Decodes the node assertion envelope and validates identity, version, and"]
#[doc = r" the single chain entry."]
pub(super) fn get_info(bytes: &[u8]) -> Result<NodeInfo, DecodeError> {
    let deprecated_chain = deprecated_chain(bytes)?;
    let decoded = GetInfoResponse::decode(bytes)
        .map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?;
    let id = &decoded.identity_pubkey;
    if id.len() != 66 {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    let id = id
        .parse()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    let version = &decoded.version;
    validate_version(version)?;
    let [chain] = decoded.chains.as_slice() else {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    };
    if let Some(chain_name) = deprecated_chain {
        let chain_name = std::str::from_utf8(chain_name)
            .map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?;
        if !chain_name.is_empty() && chain_name != "bitcoin" {
            return Err(DecodeError::InvalidField(Cause::Rejected));
        }
    }
    let network = match chain.network.as_str() {
        "mainnet" => Network::Bitcoin,
        "testnet" => Network::Testnet,
        "testnet4" => Network::Testnet4,
        "signet" => Network::Signet,
        "regtest" => Network::Regtest,
        _ => return Err(DecodeError::InvalidField(Cause::Rejected)),
    };
    Ok(NodeInfo {
        id,
        network,
        version: version.to_owned(),
    })
}

#[doc = r" Scans the exact envelope and returns the last deprecated `Chain.chain` bytes."]
fn deprecated_chain(bytes: &[u8]) -> Result<Option<&[u8]>, DecodeError> {
    let mut deprecated_chain = None;
    scan::<_, ScanError>(bytes, GET_INFO_SCALARS, |number, value| {
        if number == GET_INFO_CHAINS {
            let entry = value
                .as_bytes()
                .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
            scan::<_, ScanError>(entry, CHAIN_SCALARS, |field, value| {
                if field == CHAIN_CHAIN_FIELD {
                    deprecated_chain = Some(
                        value
                            .as_bytes()
                            .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
                    );
                }
                Ok(())
            })?;
        }
        Ok(())
    })
    .map_err(DecodeError::from)?;
    Ok(deprecated_chain)
}

fn validate_version(version: &str) -> Result<(), DecodeError> {
    if version.is_empty()
        || version.len() > 128
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' ')
    {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    Ok(())
}
