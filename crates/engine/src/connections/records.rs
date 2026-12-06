#![doc = "Offline pages and exact lookups of a connection's retained source records."]

mod selection;

use crate::Engine;
use bitcoin::{
    OutPoint, Txid,
    hashes::Hash as _,
    hex::{DisplayHex as _, FromHex as _},
};
use clams_ledger::ConnectionId;
use clams_source::RecordEncoding;
use clams_storage_sqlite::{
    LndOutputAssertion,
    api::{Page, StorageError},
};
use selection::Reader;

#[doc = "The retained source record collection selected by a caller."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionRecordKind {
    #[doc = "Node invoices."]
    Invoices,
    #[doc = "Node or Phoenixd payments."]
    Payments,
    #[doc = "Node forwards."]
    Forwards,
    #[doc = "Open and closed node channels."]
    Channels,
    #[doc = "Node wallet output facts."]
    WalletOutputs,
    #[doc = "Bitcoin, Liquid or NWC transactions."]
    Transactions,
}

impl ConnectionRecordKind {
    #[doc = "The command-line spelling of this collection."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Invoices => "invoices",
            Self::Payments => "payments",
            Self::Forwards => "forwards",
            Self::Channels => "channels",
            Self::WalletOutputs => "wallet-outputs",
            Self::Transactions => "transactions",
        }
    }
}

impl std::str::FromStr for ConnectionRecordKind {
    type Err = StorageError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "invoices" => Ok(Self::Invoices), "payments" => Ok(Self::Payments), "forwards" => Ok(Self::Forwards),
            "channels" => Ok(Self::Channels), "wallet-outputs" => Ok(Self::WalletOutputs), "transactions" => Ok(Self::Transactions),
            _ => Err(StorageError::InvalidInput("record kind must be invoices, payments, forwards, channels, wallet-outputs or transactions".into())),
        }
    }
}

#[doc = "One retained provider record or typed wallet-output fact."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConnectionSourceRecord {
    #[doc = "The provider's retained record bytes and their encoding."]
    Bytes {
        #[doc = "The stored wire encoding."]
        encoding: RecordEncoding,
        #[doc = "Exact retained bytes."]
        bytes: Vec<u8>,
    },
    #[doc = "LND retains wallet output ownership as typed facts rather than an original record."]
    WalletOutput(LndOutputAssertion),
}

impl Engine {
    #[doc = "Lists retained record IDs in the archive's key order, resuming exclusively after the returned cursor."]
    #[doc = "A full final page may return a cursor followed by an empty page. No provider is contacted."]
    #[doc = "# Errors"]
    #[doc = "Rejects unknown connections, unsupported collections, invalid cursors and page sizes; returns archive failures."]
    pub fn connection_records_page(
        &self,
        connection: ConnectionId,
        kind: ConnectionRecordKind,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Page<String, String>, StorageError> {
        let reader = self.record_reader(connection, kind)?;
        let entries = match reader {
            Reader::Lightning(kind) => native_keys(
                self.store
                    .lnd_records_browse_page(connection, kind, hex_key(after)?.as_deref(), limit)?
                    .into_iter()
                    .map(|record| record.provider_id),
            ),
            Reader::Nwc => native_keys(
                self.store
                    .nwc_transactions_page(
                        connection,
                        clams_storage_sqlite::KeyedRows::All,
                        hex_key(after)?.as_deref(),
                        limit,
                    )?
                    .into_iter()
                    .map(|record| record.provider_id),
            ),
            Reader::Phoenixd => native_keys(
                self.store
                    .phoenixd_payments_page(
                        connection,
                        clams_storage_sqlite::KeyedRows::All,
                        hex_key(after)?.as_deref(),
                        limit,
                    )?
                    .into_iter()
                    .map(|record| record.provider_id),
            ),
            Reader::LndOutputs => self
                .store
                .lnd_output_assertions_page(
                    connection,
                    after.map(str::parse::<OutPoint>).transpose().map_err(
                        StorageError::invalid_because("invalid wallet output cursor"),
                    )?,
                    limit,
                )?
                .into_iter()
                .map(|row| {
                    let id = OutPoint::new(row.txid, row.vout).to_string();
                    (id.clone(), id)
                })
                .collect(),
            Reader::Bitcoin(network) => self
                .store
                .chain_history_page(connection, network, transaction_cursor(after)?, limit)?
                .into_iter()
                .map(|row| (row.txid.to_string(), format!("{}:{}", row.height, row.txid)))
                .collect(),
            Reader::Liquid => self
                .read()?
                .view()
                .liquid_archive_history(
                    connection,
                    transaction_cursor(after)?.map(|(height, txid)| (height, txid.to_byte_array())),
                    limit,
                )?
                .into_iter()
                .map(|row| {
                    let id = Txid::from_byte_array(row.txid);
                    (id.to_string(), format!("{}:{id}", row.height))
                })
                .collect(),
        };
        let next = if entries.len() == limit {
            entries.last().map(|(_, key)| key.clone())
        } else {
            None
        };
        Ok(Page {
            items: entries.into_iter().map(|(id, _)| id).collect(),
            next,
        })
    }

    #[doc = "Reads one record held by the selected connection, using an ID from its record list."]
    #[doc = "# Errors"]
    #[doc = "Rejects unknown connections, unsupported collections and invalid IDs; returns archive failures."]
    pub fn connection_source_record(
        &self,
        connection: ConnectionId,
        kind: ConnectionRecordKind,
        id: &str,
    ) -> Result<Option<ConnectionSourceRecord>, StorageError> {
        match self.record_reader(connection, kind)? {
            Reader::Lightning(kind) => lookup_by_id(id, |bytes| {
                Ok(self.store.lnd_record(connection, kind, bytes)?.map(|row| {
                    ConnectionSourceRecord::Bytes {
                        encoding: row.record.encoding,
                        bytes: row.record.bytes,
                    }
                }))
            }),
            Reader::Nwc => lookup_by_id(id, |bytes| {
                Ok(self
                    .store
                    .nwc_transaction(connection, bytes)?
                    .map(|row| json_record(row.record)))
            }),
            Reader::Phoenixd => lookup_by_id(id, |bytes| {
                Ok(self
                    .store
                    .phoenixd_payment(connection, bytes)?
                    .map(|row| json_record(row.record)))
            }),
            Reader::LndOutputs => Ok(self
                .store
                .lnd_output_assertion(
                    connection,
                    id.parse()
                        .map_err(StorageError::invalid_because("invalid wallet output ID"))?,
                )?
                .map(ConnectionSourceRecord::WalletOutput)),
            Reader::Bitcoin(network) => Ok(self
                .store
                .connection_chain_transaction(
                    connection,
                    network,
                    id.parse()
                        .map_err(StorageError::invalid_because("invalid transaction ID"))?,
                )?
                .map(|row| ConnectionSourceRecord::Bytes {
                    encoding: RecordEncoding::BitcoinConsensus,
                    bytes: row.bytes,
                })),
            Reader::Liquid => {
                let txid: elements::Txid = id.parse().map_err(StorageError::invalid_because(
                    "invalid Liquid transaction ID",
                ))?;
                let read = self.read()?;
                let Some(genesis) = read.view().liquid_genesis(connection)? else {
                    return Ok(None);
                };
                Ok(read
                    .view()
                    .liquid_connection_transaction(
                        connection,
                        &genesis.to_string(),
                        txid.to_byte_array(),
                    )?
                    .map(|bytes| ConnectionSourceRecord::Bytes {
                        encoding: RecordEncoding::OpaqueBytes,
                        bytes,
                    }))
            }
        }
    }

    fn record_reader(
        &self,
        connection: ConnectionId,
        kind: ConnectionRecordKind,
    ) -> Result<Reader, StorageError> {
        let descriptor = self
            .read()?
            .connection_descriptor(connection)?
            .ok_or_else(|| {
                StorageError::MissingDependency("connection is not registered".into())
            })?;
        Reader::select(&descriptor, kind)
    }
}

fn native_keys(ids: impl Iterator<Item = Vec<u8>>) -> Vec<(String, String)> {
    ids.map(|id| {
        let cursor = id.as_hex().to_string();
        let display = format_provider_id(&id);
        (display, cursor)
    })
    .collect()
}

fn format_provider_id(bytes: &[u8]) -> String {
    if !bytes.is_empty()
        && bytes.iter().all(|byte| (0x21..=0x7E).contains(byte))
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return text.to_owned();
    }
    bytes.as_hex().to_string()
}

fn lookup_by_id<T>(
    id: &str,
    mut fetch: impl FnMut(&[u8]) -> Result<Option<T>, StorageError>,
) -> Result<Option<T>, StorageError> {
    if id.is_empty() {
        return Err(StorageError::InvalidInput(
            "record ID must not be empty".to_owned(),
        ));
    }
    if let Some(found) = fetch(id.as_bytes())? {
        return Ok(Some(found));
    }
    if id.len().is_multiple_of(2) && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        let decoded = hex_id(id)?;
        return fetch(&decoded);
    }
    Ok(None)
}

fn hex_key(value: Option<&str>) -> Result<Option<Vec<u8>>, StorageError> {
    value.map(hex_id).transpose()
}

fn hex_id(value: &str) -> Result<Vec<u8>, StorageError> {
    Vec::from_hex(value).map_err(StorageError::invalid_because(
        "record ID or cursor must be hexadecimal from connection records list",
    ))
}

fn transaction_cursor(value: Option<&str>) -> Result<Option<(u32, Txid)>, StorageError> {
    value
        .map(|value| {
            let (height, txid) = value.split_once(':').ok_or_else(|| {
                StorageError::InvalidInput(
                    "transaction cursor must be HEIGHT:TXID from connection records list".into(),
                )
            })?;
            Ok((
                height
                    .parse()
                    .map_err(StorageError::invalid_because("invalid cursor height"))?,
                txid.parse().map_err(StorageError::invalid_because(
                    "invalid cursor transaction ID",
                ))?,
            ))
        })
        .transpose()
}

fn json_record(bytes: Vec<u8>) -> ConnectionSourceRecord {
    ConnectionSourceRecord::Bytes {
        encoding: RecordEncoding::Json,
        bytes,
    }
}
