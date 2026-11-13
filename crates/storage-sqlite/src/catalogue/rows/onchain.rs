#![doc = r" On-chain source records stored as typed `catalogue_onchain_sources` columns."]

use clams_ledger::Revision;
use rusqlite::{Row, Transaction, params};

use super::{RecordTable, column, parsed, unknown_token};
use crate::api::StorageError;
use crate::api::catalogue::{
    BitcoinRpcSourceSettings, ElectrumSourceSettings, EsploraSourceSettings, OnchainChain,
    OnchainSourceDefinition, OnchainSourceKind, OnchainSourceRecord, OnchainSourceSettings,
};
use crate::codec::map_sql_error;

#[doc = r" The on-chain source columns and their decoder."]
pub(crate) const ONCHAIN_SOURCES: RecordTable<OnchainSourceRecord> = RecordTable {
    table: "catalogue_onchain_sources",
    columns: "id,label,chain,kind,target,timeout_seconds,cookie_path,revision",
    decode,
    attach: None,
};

fn settings(row: &Row<'_>) -> Result<OnchainSourceSettings, StorageError> {
    let url: String = column(row, "target")?;
    let timeout_seconds: u64 = column(row, "timeout_seconds")?;
    let kind: String = column(row, "kind")?;
    let cookie_path: Option<String> = column(row, "cookie_path")?;
    Ok(match (kind.as_str(), cookie_path) {
        ("electrum", None) => OnchainSourceSettings::Electrum(ElectrumSourceSettings {
            url,
            timeout_seconds,
        }),
        ("esplora", None) => OnchainSourceSettings::Esplora(EsploraSourceSettings {
            url,
            timeout_seconds,
        }),
        ("bitcoin-rpc", Some(cookie_path)) => {
            OnchainSourceSettings::BitcoinRpc(BitcoinRpcSourceSettings {
                url,
                timeout_seconds,
                cookie_path,
            })
        }
        ("electrum" | "esplora", Some(_)) | ("bitcoin-rpc", None) => {
            return Err(StorageError::Corruption(format!(
                "onchain source of kind {kind} has a cookie path only Bitcoin Core RPC sources keep"
            )));
        }
        (other, _) => return Err(unknown_token("onchain source kind", other)),
    })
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
            id: parsed(row, "id", "invalid onchain source identity")?,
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
    tx.execute(
        "INSERT INTO catalogue_onchain_sources(id,label,chain,kind,target,timeout_seconds,cookie_path,revision) \
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(id) DO UPDATE SET \
         label=excluded.label,chain=excluded.chain,kind=excluded.kind,target=excluded.target,\
         timeout_seconds=excluded.timeout_seconds,cookie_path=excluded.cookie_path,revision=excluded.revision",
        params![
            record.definition.id.to_string(),
            record.definition.label,
            record.definition.chain.as_str(),
            kind.as_str(),
            settings.target(),
            settings.timeout_seconds(),
            cookie_path(settings),
            record.revision.0
        ],
    )
    .map_err(|e| map_sql_error("writing onchain source", e))?;
    Ok(())
}
