#![doc = "Identification of source records."]
use super::{
    DatasetKind, Map, NormalizeError, SourceLimits, SourceProtocol, SourceRecordId, Value, hex,
    invalid, lnd_forward_identity, optional_hash_field, optional_u64, u64_field,
};

#[doc = r" Recovers the stable source identity of one retained provider row, decoding it fully when it decodes"]
#[doc = r" and falling back to its structural identity when it does not."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the row exceeds the payload bound, is not the encoding its source"]
#[doc = r" version retains, or carries no establishable identity."]
pub fn identify_source_record(
    version: &super::SourceVersion,
    dataset: DatasetKind,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<SourceRecordId, NormalizeError> {
    super::enforce_limit("payload", bytes.len(), limits.max_payload_bytes)?;
    #[cfg(feature = "lnd-grpc")]
    if *version == crate::lnd_grpc::source_version() {
        return identify_grpc_row(version, dataset, bytes);
    }
    let protocol = version.protocol;
    let object = super::json_object(bytes, protocol, dataset)?;
    if let Ok(decoded) = super::decode_record(protocol, dataset, bytes, limits) {
        return Ok(decoded.source_id);
    }
    identify_record(protocol, dataset, &object, bytes, limits)
}

#[cfg(feature = "lnd-grpc")]
fn identify_grpc_row(
    version: &super::SourceVersion,
    dataset: DatasetKind,
    bytes: &[u8],
) -> Result<SourceRecordId, NormalizeError> {
    match dataset {
        DatasetKind::Transactions => super::lnd_grpc_review::transaction_row_identity(bytes),
        DatasetKind::OpenChannels | DatasetKind::ClosedChannels => {
            super::lnd_grpc_review::channel_row_identity(bytes, dataset)
        }
        DatasetKind::Invoices
        | DatasetKind::Payments
        | DatasetKind::Forwards
        | DatasetKind::Channels
        | DatasetKind::ChannelMovements
        | DatasetKind::ChainMovements => Err(NormalizeError::UnsupportedRecord {
            protocol: version.protocol,
            dataset,
            detail: "LND gRPC settlement rows are identified by their decoder",
        }),
    }
}

pub(super) fn identify_record(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    object: &Map<String, Value>,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<SourceRecordId, NormalizeError> {
    match protocol {
        SourceProtocol::Cln => identify_cln_record(dataset, object),
        SourceProtocol::Lnd => identify_lnd_record(dataset, object, bytes, limits),
        SourceProtocol::Nwc => Err(super::nwc_payment::unsupported_unbound()),
        SourceProtocol::LightningCsv => Err(NormalizeError::UnsupportedRecord {
            protocol,
            dataset,
            detail: "mapped Lightning CSV records require a mapping",
        }),
        SourceProtocol::Phoenixd => Err(NormalizeError::UnsupportedRecord {
            protocol,
            dataset,
            detail: "Phoenixd native payments are review-only",
        }),
    }
}

fn identify_cln_record(
    dataset: DatasetKind,
    object: &Map<String, Value>,
) -> Result<SourceRecordId, NormalizeError> {
    let source_id = match dataset {
        DatasetKind::Forwards => cln_forward_source_id(object)?,
        DatasetKind::Payments => {
            let created_index = object
                .get("created_index")
                .and_then(Value::as_u64)
                .filter(|index| *index > 0)
                .ok_or_else(|| {
                    invalid(
                        SourceProtocol::Cln,
                        dataset,
                        "invalid positive created_index",
                    )
                })?;
            SourceRecordId::new(&format!("cln-payment-index:{created_index}"))?
        }
        DatasetKind::Invoices => cln_invoice_source_id(object)?,
        DatasetKind::ChannelMovements => movement_source_id(
            object,
            SourceProtocol::Cln,
            dataset,
            "cln-channel-movement-index",
        )?,
        DatasetKind::ChainMovements => movement_source_id(
            object,
            SourceProtocol::Cln,
            dataset,
            "cln-chain-movement-index",
        )?,
        DatasetKind::OpenChannels | DatasetKind::ClosedChannels => {
            return Err(NormalizeError::UnsupportedRecord {
                protocol: SourceProtocol::Cln,
                dataset,
                detail: "native channel snapshots are LND only",
            });
        }
        DatasetKind::Channels => channel_source_id(object, SourceProtocol::Cln)?,
        DatasetKind::Transactions => {
            let txid = optional_hash_field(object, "txid", SourceProtocol::Cln, dataset)?
                .or(optional_hash_field(
                    object,
                    "tx_hash",
                    SourceProtocol::Cln,
                    dataset,
                )?)
                .ok_or_else(|| invalid(SourceProtocol::Cln, dataset, "missing txid/tx_hash"))?;
            SourceRecordId::new(&format!(
                "{}-transaction:{}",
                SourceProtocol::Cln.as_str(),
                hex(&txid)
            ))?
        }
    };
    Ok(source_id)
}

fn identify_lnd_record(
    dataset: DatasetKind,
    object: &Map<String, Value>,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<SourceRecordId, NormalizeError> {
    let source_id = match dataset {
        DatasetKind::Forwards => {
            let (id, _, _) = lnd_forward_identity(object)?;
            return Ok(id);
        }
        DatasetKind::Transactions => {
            return super::transaction::lnd_transaction_metadata(bytes, limits);
        }
        DatasetKind::Payments => {
            let payment_index = u64_field(object, "payment_index", SourceProtocol::Lnd, dataset)?;
            if payment_index == 0 {
                return Err(invalid(
                    SourceProtocol::Lnd,
                    dataset,
                    "payment_index must be positive",
                ));
            }
            SourceRecordId::new(&format!("lnd-payment-index:{payment_index}"))?
        }
        DatasetKind::Invoices => {
            let add_index = u64_field(object, "add_index", SourceProtocol::Lnd, dataset)?;
            if add_index == 0 {
                return Err(invalid(
                    SourceProtocol::Lnd,
                    dataset,
                    "add_index must be positive",
                ));
            }
            SourceRecordId::new(&format!("lnd-invoice-index:{add_index}"))?
        }
        DatasetKind::ChannelMovements | DatasetKind::ChainMovements => {
            return Err(NormalizeError::UnsupportedRecord {
                protocol: SourceProtocol::Lnd,
                dataset,
                detail: "native movement datasets are Core Lightning only",
            });
        }
        dataset @ (DatasetKind::OpenChannels | DatasetKind::ClosedChannels) => {
            let prefix = if dataset == DatasetKind::OpenChannels {
                "lnd-open-channel"
            } else {
                "lnd-closed-channel"
            };
            super::lnd_channel_identity::identity_from_object(object, prefix)
                .map_err(|error| {
                    super::lnd_channel_identity::normalization_error(
                        SourceProtocol::Lnd,
                        dataset,
                        error,
                    )
                })?
                .source_id()
                .clone()
        }
        DatasetKind::Channels => channel_source_id(object, SourceProtocol::Lnd)?,
    };
    Ok(source_id)
}

fn cln_forward_source_id(object: &Map<String, Value>) -> Result<SourceRecordId, NormalizeError> {
    let protocol = SourceProtocol::Cln;
    let dataset = DatasetKind::Forwards;
    let created_index = optional_u64(object, "created_index", protocol, dataset)?
        .filter(|index| *index > 0)
        .ok_or_else(|| invalid(protocol, dataset, "invalid positive created_index"))?;
    SourceRecordId::new(&format!("cln-forward-index:{created_index}")).map_err(NormalizeError::from)
}

fn movement_source_id(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
    dataset: DatasetKind,
    prefix: &str,
) -> Result<SourceRecordId, NormalizeError> {
    let created_index = object
        .get("created_index")
        .and_then(Value::as_u64)
        .filter(|index| *index > 0)
        .ok_or_else(|| invalid(protocol, dataset, "invalid positive created_index"))?;
    SourceRecordId::new(&format!("{prefix}:{created_index}")).map_err(NormalizeError::from)
}

pub(super) fn cln_invoice_source_id(
    object: &Map<String, Value>,
) -> Result<SourceRecordId, NormalizeError> {
    let protocol = SourceProtocol::Cln;
    let dataset = DatasetKind::Invoices;
    let created_index = object
        .get("created_index")
        .and_then(Value::as_u64)
        .filter(|index| *index > 0)
        .ok_or_else(|| invalid(protocol, dataset, "invalid positive integer created_index"))?;
    SourceRecordId::new(&format!("cln-invoice-index:{created_index}")).map_err(NormalizeError::from)
}

pub(super) fn channel_source_id(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
) -> Result<SourceRecordId, NormalizeError> {
    let (txid, output_index) = super::channel::required_channel_funding(object, protocol)?;
    super::channel::channel_record_id(protocol, txid, output_index)
}
