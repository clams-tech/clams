#![doc = r" On-chain source records stored as typed `catalogue_onchain_sources` columns."]

use clams_ledger::Revision;
use rusqlite::{Row, Transaction, params};

use super::{RecordTable, column, unknown_token, uuid_id};
use crate::api::StorageError;
use crate::api::catalogue::{
    BitcoinRpcSourceSettings, OnchainChain, OnchainServerSettings, OnchainSourceDefinition,
    OnchainSourceKind, OnchainSourceRecord, OnchainSourceSettings, OnchainTls,
};
use crate::codec::{map_sql_error, onchain_source_blob};

#[doc = r" The on-chain source columns and their decoder."]
pub(crate) const ONCHAIN_SOURCES: RecordTable<OnchainSourceRecord> = RecordTable {
    table: "catalogue_onchain_sources",
    columns: "id,label,chain,kind,target,timeout_seconds,cookie_path,revision,tls_mode,tls_certificate",
    decode,
    attach: None,
};

fn settings(row: &Row<'_>) -> Result<OnchainSourceSettings, StorageError> {
    let url: String = column(row, "target")?;
    let timeout_seconds: u64 = column(row, "timeout_seconds")?;
    let kind: String = column(row, "kind")?;
    let cookie_path: Option<String> = column(row, "cookie_path")?;
    let tls = tls(row)?;
    Ok(match (kind.as_str(), cookie_path, tls) {
        ("electrum", None, tls) => OnchainSourceSettings::Electrum(OnchainServerSettings {
            url,
            timeout_seconds,
            tls,
        }),
        ("esplora", None, tls) => OnchainSourceSettings::Esplora(OnchainServerSettings {
            url,
            timeout_seconds,
            tls,
        }),
        ("bitcoin-rpc", Some(cookie_path), None) => {
            OnchainSourceSettings::BitcoinRpc(BitcoinRpcSourceSettings {
                url,
                timeout_seconds,
                cookie_path,
            })
        }
        ("electrum" | "esplora", Some(_), _) | ("bitcoin-rpc", _, _) => {
            return Err(StorageError::Corruption(format!(
                "onchain source of kind {kind} has unsupported cookie or TLS settings"
            )));
        }
        (other, _, _) => return Err(unknown_token("onchain source kind", other)),
    })
}

fn tls(row: &Row<'_>) -> Result<Option<OnchainTls>, StorageError> {
    let mode: Option<String> = column(row, "tls_mode")?;
    let bytes: Option<Vec<u8>> = column(row, "tls_certificate")?;
    match (mode.as_deref(), bytes) {
        (None, None) => Ok(None),
        (Some("custom-ca"), Some(bytes)) => Ok(Some(OnchainTls::Ca(bytes))),
        (Some("pinned-certificate"), Some(bytes)) => Ok(Some(OnchainTls::Leaf(bytes))),
        _ => Err(StorageError::Corruption(
            "invalid onchain TLS material".to_owned(),
        )),
    }
}

fn chain(row: &Row<'_>) -> Result<OnchainChain, StorageError> {
    let chain: String = column(row, "chain")?;
    match chain.as_str() {
        "bitcoin" => Ok(OnchainChain::Bitcoin),
        "liquid" => Ok(OnchainChain::Liquid),
        other => Err(unknown_token("onchain source chain", other)),
    }
}

fn decode(row: &Row<'_>) -> Result<OnchainSourceRecord, StorageError> {
    let record = OnchainSourceRecord {
        definition: OnchainSourceDefinition {
            id: uuid_id(row, "id", "onchain source")?,
            label: column(row, "label")?,
            chain: chain(row)?,
            settings: settings(row)?,
        },
        revision: Revision(column(row, "revision")?),
    };
    record.validate()?;
    Ok(record)
}

const fn cookie_path(settings: &OnchainSourceSettings) -> Option<&str> {
    match settings {
        OnchainSourceSettings::BitcoinRpc(settings) => Some(settings.cookie_path.as_str()),
        OnchainSourceSettings::Electrum(_) | OnchainSourceSettings::Esplora(_) => None,
    }
}

#[doc = r" Inserts or replaces the row of `record`, keeping any retirement mark."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns adapter errors from the write."]
pub(crate) fn write_onchain_source(
    tx: &Transaction<'_>,
    record: &OnchainSourceRecord,
) -> Result<(), StorageError> {
    let settings = &record.definition.settings;
    let kind: OnchainSourceKind = settings.kind();
    let tls = settings.tls();
    let certificate = tls.map(|tls| match tls {
        OnchainTls::Ca(bytes) | OnchainTls::Leaf(bytes) => bytes,
    });
    tx.execute(
        "INSERT INTO catalogue_onchain_sources(id,label,chain,kind,target,timeout_seconds,cookie_path,revision,tls_mode,tls_certificate) \
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(id) DO UPDATE SET \
         label=excluded.label,chain=excluded.chain,kind=excluded.kind,target=excluded.target,\
         timeout_seconds=excluded.timeout_seconds,cookie_path=excluded.cookie_path,revision=excluded.revision,\
         tls_mode=excluded.tls_mode,tls_certificate=excluded.tls_certificate",
        params![
            onchain_source_blob(record.definition.id),
            record.definition.label,
            record.definition.chain.as_str(),
            kind.as_str(),
            settings.target(),
            settings.timeout_seconds(),
            cookie_path(settings),
            record.revision.0,
            tls.map(OnchainTls::mode),
            certificate
        ],
    )
    .map_err(|e| map_sql_error("writing onchain source", e))?;
    Ok(())
}
